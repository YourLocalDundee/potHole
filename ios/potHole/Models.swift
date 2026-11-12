import Foundation

// What crosses to Rust, read and written in the same order as the Android app (`Wire.kt`, `Updates.kt`).

/// A state on the phone.
struct Kept: Identifiable {
    let state: String, seq: Int64, builtAt: Int64, bytes: Int64
    var id: String { state }

    static func read(_ r: WireIn) -> [Kept] { r.list { Kept(state: r.text(), seq: r.i64(), builtAt: r.i64(), bytes: r.i64()) } }
}

/// One result row, as Rust worked it out.
struct Row: Identifiable {
    let name, brand, store, city: String
    let weightG: Double
    let label: String
    let price, effPrice, pricePerG, miles: Double
    let source: String
    let groupOffers, groupStores: UInt32
    let itemId: Int64
    let tier, storeId: UInt32
    let original, afterTax, typicalPerG, trust: Double
    let license: String
    let thc: Double
    let thcUnit: String
    let stock: Int64
    let reasons, notes: String
    /// Its store's drive minutes (NaN unless drive times were asked for).
    let driveMin: Double
    var id: String { "\(itemId)-\(tier)" }

    static func read(_ r: WireIn) -> Row {
        Row(
            name: r.text(), brand: r.text(), store: r.text(), city: r.text(), weightG: r.f64(), label: r.text(), price: r.f64(),
            effPrice: r.f64(), pricePerG: r.f64(), miles: r.f64(), source: r.text(), groupOffers: r.u32(), groupStores: r.u32(),
            itemId: r.i64(), tier: r.u32(), storeId: r.u32(), original: r.f64(), afterTax: r.f64(), typicalPerG: r.f64(),
            trust: r.f64(), license: r.text(), thc: r.f64(), thcUnit: r.text(), stock: r.i64(), reasons: r.text(), notes: r.text(),
            driveMin: r.f64()
        )
    }
}

/// A store's pin, coloured by Rust from its cheapest matching price per gram.
struct Pin: Identifiable {
    let id: UInt32
    let lat, lon: Double
    let name: String
    let matches, argb: UInt32
    let label: String
}

/// A filter choice, how many offers it has, and its label when the value is an id (stores).
struct Choice: Hashable {
    let value: String, count: UInt32, label: String
}

struct Found {
    let offers, stores: UInt32
    let ms, squareMiles: Double
    let rows: [Row]
    let pins: [Pin]
    let facets: [String: [Choice]]
    let warnings: [String]

    static func read(_ r: WireIn) -> Found {
        let offers = r.u32(), stores = r.u32(), ms = r.f64(), sq = r.f64()
        let rows = r.list { Row.read(r) }
        let pins = r.list { Pin(id: r.u32(), lat: r.f64(), lon: r.f64(), name: r.text(), matches: r.u32(), argb: r.u32(), label: r.text()) }
        var facets: [String: [Choice]] = [:]
        for _ in 0..<r.u32() {
            let name = r.text()
            facets[name] = r.list { Choice(value: r.text(), count: r.u32(), label: r.text()) }
        }
        return Found(offers: offers, stores: stores, ms: ms, squareMiles: sq, rows: rows, pins: pins, facets: facets, warnings: r.list { r.text() })
    }
}

/// What to search for, around a point (`Search.request` in `Wire.kt`; the state is left to Rust).
struct Wants {
    var lat: Double, lon: Double
    var miles: Double = 25
    var text = ""
    /// "" is cheapest per gram; also price, distance, deal_score.
    var sort = ""
    var productType = ""
    var onSaleOnly = false
    var group = true

    func request(limit: UInt32 = 500, withTimes: Bool = false) -> Data {
        let w = WireOut().text("")
        w.u8(0).f64(lat).f64(lon)
        w.f64(miles).u32(0).u8(group ? 1 : 0).u32(limit).text(text).text(sort)
        var filters: [(String, (WireOut) -> Void)] = []
        if !productType.isEmpty { filters.append(("productTypes", { $0.u8(0).u32(1).text(productType) })) }
        if onSaleOnly { filters.append(("onSaleOnly", { $0.u8(2) })) }
        w.u32(UInt32(filters.count))
        for (name, write) in filters {
            w.text(name)
            write(w)
        }
        w.f64(0).u8(0).u8(withTimes ? 1 : 0)
        return w.data
    }
}

/// A place to jump to: a label, a point, and a box (west, south, east, north; NaN when none).
struct Place: Identifiable, Hashable {
    let label: String, lat: Double, lon: Double
    var id: String { "\(label)|\(lat)|\(lon)" }

    static func read(_ r: WireIn) -> [Place] {
        r.list {
            let p = Place(label: r.text(), lat: r.f64(), lon: r.f64())
            _ = (r.f64(), r.f64(), r.f64(), r.f64())
            return p
        }
    }
}

/// A state the server has: its sequence, when it was built and its whole file's bytes.
struct Offered: Identifiable {
    let state: String, seq: Int64, builtAt: Int64, bytes: Int64
    var id: String { state }
}

/// One state's result of an update: the sequence it had (0 for none) and has now, bytes downloaded, and how.
struct StateResult {
    let state: String, from: Int64, to: Int64, downloaded: Int64, how: String
}

struct UpdateOutcome {
    let reached: Bool, note: String, offered: [Offered], results: [StateResult], alerts: UInt32, lastCheck: Int64, next: Int64

    /// 1 to download and apply (0 only looks), then the states to add.
    static func request(apply: Bool, add: [String] = []) -> Data {
        let w = WireOut().u8(apply ? 1 : 0).u32(UInt32(add.count))
        add.forEach { w.text($0) }
        return w.data
    }

    static func read(_ r: WireIn) -> UpdateOutcome {
        let reached = r.u8() == 1, note = r.text()
        let offered = r.list { Offered(state: r.text(), seq: r.i64(), builtAt: r.i64(), bytes: r.i64()) }
        let results = r.list { StateResult(state: r.text(), from: r.i64(), to: r.i64(), downloaded: r.i64(), how: r.text()) }
        return UpdateOutcome(reached: reached, note: note, offered: offered, results: results, alerts: r.u32(), lastCheck: r.i64(), next: r.i64())
    }
}

/// A store's address for directions (profile op 24: by store id, or by exact place when the id is 0).
struct Address {
    let street, city, state, stateName, zip: String

    var line: String {
        [street, city, [state, zip].filter { !$0.isEmpty }.joined(separator: " ")].filter { !$0.isEmpty }.joined(separator: ", ")
    }

    static func of(storeId: UInt32, lat: Double, lon: Double) -> Address? {
        guard let r = try? Core.ask(.profile, WireOut().u8(24).u32(storeId).f64(lat).f64(lon).data) else { return nil }
        let a = Address(street: r.text(), city: r.text(), state: r.text(), stateName: r.text(), zip: r.text())
        return a.street.isEmpty && a.city.isEmpty ? nil : a
    }
}
