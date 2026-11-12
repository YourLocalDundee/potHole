import MapKit
import SwiftUI
import UIKit

@main
struct PotHoleApp: App {
    @StateObject private var model = AppModel()

    var body: some Scene {
        WindowGroup {
            TabView {
                SearchView().tabItem { Label("Search", systemImage: "magnifyingglass") }
                SettingsView().tabItem { Label("Settings", systemImage: "gearshape") }
            }
            .environmentObject(model)
            .task { await model.start() }
            .sheet(isPresented: $model.showStatePicker) { StatePicker().environmentObject(model) }
        }
    }
}

func money(_ x: Double) -> String { x.isNaN ? "" : String(format: "$%.2f", x) }

/// Search: where, what, the map with the stores' pins, and the rows.
struct SearchView: View {
    @EnvironmentObject var model: AppModel
    @State private var placeText = ""
    @State private var placeChoices: [Place] = []
    @State private var camera: MapCameraPosition = .automatic
    @State private var picked: Row?

    var body: some View {
        NavigationStack {
            List {
                Section {
                    HStack {
                        TextField("City, ZIP or address", text: $placeText)
                            .textInputAutocapitalization(.words)
                            .onSubmit { Task { placeChoices = await model.places(placeText) } }
                        Button { model.useMyLocation() } label: { Image(systemName: "location.fill") }
                            .accessibilityLabel("Use where you are")
                    }
                    ForEach(placeChoices) { p in
                        Button(p.label) {
                            placeChoices = []
                            placeText = p.label
                            Task { await model.go(to: p) }
                        }
                    }
                    if !model.placeLabel.isEmpty && placeChoices.isEmpty {
                        Text("Around: \(model.placeLabel)").font(.footnote).foregroundStyle(.secondary)
                    }
                }
                Section("What") {
                    TextField("Strain, brand or product", text: $model.wants.text).onSubmit { Task { await model.search() } }
                    Stepper(value: $model.wants.miles, in: 1...200, step: 5) { Text("Within \(Int(model.wants.miles)) mi") }
                    Picker("Type", selection: $model.wants.productType) {
                        Text("Every type").tag("")
                        ForEach(model.productTypes, id: \.self) { c in Text("\(c.value) (\(c.count))").tag(c.value) }
                        if !model.wants.productType.isEmpty && !model.productTypes.contains(where: { $0.value == model.wants.productType }) {
                            Text(model.wants.productType).tag(model.wants.productType)
                        }
                    }
                    Picker("Sort", selection: $model.wants.sort) {
                        Text("Cheapest per gram").tag("")
                        Text("Price").tag("price")
                        Text("Distance").tag("distance")
                        Text("Best deal").tag("deal_score")
                    }
                    Toggle("On sale only", isOn: $model.wants.onSaleOnly)
                    Button("Search") { Task { await model.search() } }.disabled(model.busy)
                }
                if !model.status.isEmpty {
                    Section { Text(model.status).font(.footnote) }
                }
                if let f = model.found, !f.pins.isEmpty {
                    Section {
                        Map(position: $camera) {
                            ForEach(f.pins) { p in
                                Marker(p.name, coordinate: CLLocationCoordinate2D(latitude: p.lat, longitude: p.lon))
                                    .tint(Color(argb: p.argb))
                            }
                            if !model.wants.lat.isNaN {
                                Marker("Here", systemImage: "mappin", coordinate: CLLocationCoordinate2D(latitude: model.wants.lat, longitude: model.wants.lon))
                                    .tint(.blue)
                            }
                        }
                        .frame(height: 260)
                        .listRowInsets(EdgeInsets())
                    }
                }
                if let f = model.found {
                    Section("\(f.rows.count) shown") {
                        ForEach(f.rows) { r in
                            Button { picked = r } label: { RowView(r: r) }.buttonStyle(.plain)
                        }
                    }
                }
            }
            .navigationTitle("potHole")
            .overlay { if model.busy { ProgressView() } }
            .onChange(of: model.wants.productType) { Task { await model.search() } }
            .onChange(of: model.wants.sort) { Task { await model.search() } }
            .onChange(of: model.wants.onSaleOnly) { Task { await model.search() } }
            .confirmationDialog(picked?.name ?? "", isPresented: Binding(get: { picked != nil }, set: { if !$0 { picked = nil } }), titleVisibility: .visible) {
                if let r = picked, let pin = model.found?.pins.first(where: { $0.id == r.storeId }) {
                    Button("Directions in Apple Maps") { Directions.apple(r: r, pin: pin) }
                    Button("Directions in Google Maps") { Directions.google(pin: pin) }
                    Button("Copy the store's address") { Directions.copy(r: r, pin: pin) }
                }
            }
        }
    }
}

/// A row as the Android app shows it: M or R, the product, size and THC, the price, the store and why.
struct RowView: View {
    let r: Row

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline) {
                if r.license == "medical" { Badge(text: "M", color: .blue) } else if r.license == "recreational" { Badge(text: "R", color: .green) }
                Text(r.name).font(.body.weight(.medium))
            }
            Text([r.brand, size, thc, stock].filter { !$0.isEmpty }.joined(separator: " · ")).font(.footnote).foregroundStyle(.secondary)
            HStack(spacing: 6) {
                Text(money(r.effPrice)).font(.headline)
                if !r.original.isNaN && r.original > r.effPrice { Text("was \(money(r.original))").font(.footnote).strikethrough().foregroundStyle(.secondary) }
                if !r.pricePerG.isNaN { Text("\(money(r.pricePerG))/g").font(.footnote) }
                if !r.afterTax.isNaN { Text("\(money(r.afterTax)) after tax").font(.footnote).foregroundStyle(.secondary) }
            }
            Text(storeLine).font(.footnote)
            if !r.reasons.isEmpty { Text(r.reasons).font(.footnote).foregroundStyle(.green) }
            if !r.notes.isEmpty { Text("Notes: \(r.notes)").font(.footnote).foregroundStyle(.orange) }
        }
        .padding(.vertical, 2)
    }

    private var size: String { !r.label.isEmpty ? r.label : (r.weightG.isNaN ? "" : String(format: "%g g", r.weightG)) }
    private var thc: String {
        if r.thc.isNaN { return "" }
        return r.thcUnit == "percent" ? String(format: "THC %g%%", r.thc) : String(format: "THC %g %@", r.thc, r.thcUnit)
    }
    private var stock: String { r.stock == 0 ? "sold out" : (1...5).contains(r.stock) ? "\(r.stock) left" : "" }
    private var storeLine: String {
        var s = "\(r.store), \(r.city) · \(String(format: "%g", r.miles)) mi"
        if !r.driveMin.isNaN { s += String(format: " · %.0f min drive", r.driveMin) }
        if !r.trust.isNaN { s += String(format: " · trust %.0f%%", r.trust) }
        if r.groupOffers > 1 { s += " · \(r.groupOffers) offers at \(r.groupStores) stores" }
        return s
    }
}

struct Badge: View {
    let text: String, color: Color
    var body: some View {
        Text(text).font(.caption2.bold()).foregroundStyle(.white).padding(.horizontal, 4).background(color, in: RoundedRectangle(cornerRadius: 4))
    }
}

extension Color {
    init(argb: UInt32) {
        self.init(.sRGB, red: Double((argb >> 16) & 0xFF) / 255, green: Double((argb >> 8) & 0xFF) / 255, blue: Double(argb & 0xFF) / 255)
    }
}

/// Directions by link: no routing in the app, as on Android.
enum Directions {
    static func apple(r: Row, pin: Pin) {
        open("https://maps.apple.com/?daddr=\(pin.lat),\(pin.lon)&dirflg=d&q=\(escape(r.store))")
    }

    /// The Google Maps app when it's installed, else the directions page.
    static func google(pin: Pin) {
        if let app = URL(string: "comgooglemaps://?daddr=\(pin.lat),\(pin.lon)&directionsmode=driving"), UIApplication.shared.canOpenURL(app) {
            UIApplication.shared.open(app)
        } else {
            open("https://www.google.com/maps/dir/?api=1&destination=\(pin.lat),\(pin.lon)&travelmode=driving")
        }
    }

    /// For DeFlock, FlockHopper or any app that takes a pasted address.
    static func copy(r: Row, pin: Pin) {
        let a = Address.of(storeId: r.storeId, lat: pin.lat, lon: pin.lon)
        UIPasteboard.general.string = a?.line ?? "\(pin.lat),\(pin.lon)"
    }

    private static func escape(_ s: String) -> String { s.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? "" }
    private static func open(_ s: String) { if let u = URL(string: s) { UIApplication.shared.open(u) } }
}

/// The server's states not on the phone, the one it's in first.
struct StatePicker: View {
    @EnvironmentObject var model: AppModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List(model.offered) { o in
                Button {
                    dismiss()
                    Task { await model.add(state: o.state) }
                } label: {
                    VStack(alignment: .leading) {
                        Text(o.state + (o.state == model.hereState ? ", where you are" : "")).font(.headline)
                        Text(String(format: "%.1f MB, data from %@", Double(o.bytes) / 1e6, date(o.builtAt))).font(.footnote).foregroundStyle(.secondary)
                    }
                }
            }
            .navigationTitle("Download a state")
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
    }
}

func date(_ ms: Int64) -> String {
    let f = DateFormatter()
    f.dateStyle = .medium
    f.timeStyle = .short
    return f.string(from: Date(timeIntervalSince1970: Double(ms) / 1000))
}

struct SettingsView: View {
    @EnvironmentObject var model: AppModel
    @AppStorage("searchTimes") private var searchTimes = false

    var body: some View {
        NavigationStack {
            List {
                Section("States on the phone") {
                    if model.states.isEmpty { Text("None yet.").foregroundStyle(.secondary) }
                    ForEach(model.states) { s in
                        VStack(alignment: .leading) {
                            Text("\(s.state) #\(s.seq)").font(.headline)
                            Text(String(format: "%.0f MB, data from %@", Double(s.bytes) / 1e6, date(s.builtAt))).font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                    Button("Add a state") { Task { await model.offerStates() } }
                    Button("Check for updates") { Task { await model.update() } }
                }
                if !model.status.isEmpty { Section { Text(model.status).font(.footnote) } }
                Section("Search") { Toggle("Show search step times", isOn: $searchTimes) }
                Section("About") {
                    Text("potHole for iPhone, early version: search, the map and directions. Trips, saved searches, price trackers and deals are on Android for now.")
                        .font(.footnote).foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Settings")
            .overlay { if model.busy { ProgressView() } }
        }
    }
}
