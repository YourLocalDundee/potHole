import CoreLocation
import Foundation
import SwiftUI

/// The app's state: the states on the phone, the last search, and what it's doing. Calls into Rust run off the main
/// thread; the published values change on it.
@MainActor
final class AppModel: NSObject, ObservableObject, CLLocationManagerDelegate {
    @Published var states: [Kept] = []
    @Published var status = ""
    @Published var busy = false
    @Published var found: Found?
    @Published var wants = Wants(lat: .nan, lon: .nan)
    @Published var placeLabel = ""
    @Published var offered: [Offered] = []
    @Published var hereState = ""
    @Published var showStatePicker = false

    private let location = CLLocationManager()
    private var wantsLocation = false

    override init() {
        super.init()
        location.delegate = self
    }

    /// The app's own folder, kept out of iCloud backups (the state files are downloads, not the person's data).
    private static var folder: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("potHole")
        try? FileManager.default.createDirectory(at: base, withIntermediateDirectories: true)
        var u = base
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? u.setResourceValues(values)
        return base
    }

    private func work<T>(_ f: @escaping () throws -> T) async -> Result<T, Error> {
        await Task.detached(priority: .userInitiated) { Result { try f() } }.value
    }

    /// Opens the states on the phone; with none, offers the server's. Then checks for updates.
    func start() async {
        busy = true
        let path = Self.folder.path
        let opened = await work { Kept.read(try Core.ask(.open, Data(path.utf8))) }
        busy = false
        switch opened {
        case .success(let s):
            states = s
            if s.isEmpty {
                status = "No state downloaded yet."
                await offerStates()
            } else {
                await update(quiet: true)
            }
        case .failure(let e):
            status = "Couldn't open the states: \(e.localizedDescription)"
        }
    }

    /// Asks the server which states it has; the one the phone is in first.
    func offerStates() async {
        busy = true
        status = "Asking the server which states it has…"
        let r = await work { UpdateOutcome.read(try Core.ask(.update, UpdateOutcome.request(apply: false))) }
        busy = false
        switch r {
        case .success(let o):
            guard o.reached else { status = o.note; return }
            let have = Set(states.map(\.state))
            offered = o.offered.filter { !have.contains($0.state) }.sorted { a, b in
                (a.state == hereState ? 0 : 1, a.state) < (b.state == hereState ? 0 : 1, b.state)
            }
            status = offered.isEmpty ? "Every state the server has is on the phone already." : ""
            showStatePicker = !offered.isEmpty
        case .failure(let e):
            status = e.localizedDescription
        }
    }

    func add(state: String) async {
        busy = true
        status = "Downloading \(state)…"
        let r = await work { UpdateOutcome.read(try Core.ask(.update, UpdateOutcome.request(apply: true, add: [state]))) }
        busy = false
        switch r {
        case .success(let o):
            let s = o.results.first { $0.state == state }
            if let s, s.to > 0, s.to != s.from { status = "\(state) downloaded (update #\(s.to))." } else { status = o.note.isEmpty ? (s?.how ?? "") : o.note }
            refreshStates()
        case .failure(let e):
            status = e.localizedDescription
        }
    }

    /// Brings the states up to date from the server.
    func update(quiet: Bool = false) async {
        if !quiet { busy = true; status = "Checking for updates…" }
        let r = await work { UpdateOutcome.read(try Core.ask(.update, UpdateOutcome.request(apply: true))) }
        busy = false
        if case .success(let o) = r {
            let changed = o.results.filter { $0.to != $0.from }
            if !quiet || !changed.isEmpty {
                status = changed.isEmpty ? (o.reached ? "Up to date." : o.note) : changed.map { "\($0.state) updated to #\($0.to)" }.joined(separator: ", ")
            }
            refreshStates()
        } else if case .failure(let e) = r, !quiet {
            status = e.localizedDescription
        }
    }

    func refreshStates() {
        if let r = try? Core.ask(.states) { states = Kept.read(r) }
    }

    // MARK: where to search

    func useMyLocation() {
        wantsLocation = true
        switch location.authorizationStatus {
        case .notDetermined: location.requestWhenInUseAuthorization()
        case .denied, .restricted: status = "Location is off for potHole: turn it on in Settings, or type a place."
        default: location.requestLocation()
        }
    }

    nonisolated func locationManagerDidChangeAuthorization(_ m: CLLocationManager) {
        Task { @MainActor in
            if wantsLocation, m.authorizationStatus == .authorizedWhenInUse || m.authorizationStatus == .authorizedAlways { m.requestLocation() }
        }
    }

    nonisolated func locationManager(_ m: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        guard let c = locations.last?.coordinate else { return }
        Task { @MainActor in
            wantsLocation = false
            wants.lat = c.latitude
            wants.lon = c.longitude
            placeLabel = "Where you are"
            await stateHere(c)
            await search()
        }
    }

    nonisolated func locationManager(_ m: CLLocationManager, didFailWithError error: Error) {
        Task { @MainActor in status = "Couldn't find where you are: \(error.localizedDescription)" }
    }

    private func stateHere(_ c: CLLocationCoordinate2D) async {
        let r = await work { try Core.ask(.stateAt, WireOut().f64(c.latitude).f64(c.longitude).data).text() }
        if case .success(let s) = r { hereState = s }
    }

    func places(_ text: String) async -> [Place] {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return [] }
        let near = wants.lat.isNaN ? nil : (wants.lat, wants.lon)
        let r = await work { () -> [Place] in
            let w = WireOut().text(trimmed)
            if let near { w.u8(1).f64(near.0).f64(near.1) } else { w.u8(0) }
            return Place.read(try Core.ask(.places, w.data))
        }
        if case .failure(let e) = r { status = e.localizedDescription }
        return (try? r.get()) ?? []
    }

    func go(to p: Place) async {
        wants.lat = p.lat
        wants.lon = p.lon
        placeLabel = p.label
        await search()
    }

    // MARK: searching

    func search() async {
        guard !wants.lat.isNaN else { status = "Pick a place, or use where you are."; return }
        guard !states.isEmpty else { status = "Download a state first (Settings)."; return }
        busy = true
        status = "Searching…"
        let req = wants.request(withTimes: UserDefaults.standard.bool(forKey: "searchTimes"))
        let start = Date()
        let r = await work { Found.read(try Core.ask(.search, req)) }
        let ms = Date().timeIntervalSince(start) * 1000
        busy = false
        switch r {
        case .success(let f):
            found = f
            let sq = f.squareMiles.isNaN ? "" : String(format: ", %.0f sq mi", f.squareMiles)
            status = String(format: "%d offers at %d stores%@: %.0f ms", f.offers, f.stores, sq, ms)
                + f.warnings.map { "\n⚠ \($0)" }.joined()
        case .failure(let e):
            status = e.localizedDescription
        }
    }

    var productTypes: [Choice] { found?.facets["productTypes"] ?? [] }
}
