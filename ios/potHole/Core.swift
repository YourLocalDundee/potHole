import Foundation

/// The Rust core (libpothole.a, rs/crates/ffi), one call per action, as on Android (`Core.kt`). The numbers are
/// `core::Op`'s.
enum Op: UInt32 {
    case open = 1, importState, search, places, stateAt, product, deals, reports, profile, trip, update, trackers, backup,
        backupProgress, updateProgress, layers, states, shape, circle
}

struct CoreError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

enum Core {
    /// One call. Some ask the network or read files: call them off the main thread.
    static func call(_ op: Op, _ input: Data = Data()) -> Data {
        let answer: PotholeBytes = input.withUnsafeBytes { raw in
            pothole_call(op.rawValue, raw.bindMemory(to: UInt8.self).baseAddress, input.count)
        }
        defer { pothole_free(answer) }
        guard let ptr = answer.ptr, answer.len > 0 else { return Data([1, 4, 0, 0, 0]) + Data("none".utf8) }
        return Data(bytes: ptr, count: answer.len)
    }

    /// One call's answer, past its first byte, or its error.
    static func ask(_ op: Op, _ input: Data = Data()) throws -> WireIn {
        try WireIn.answer(call(op, input))
    }
}

/// Writes a request: little-endian numbers, text as a u32 byte length then UTF-8 (`wire.rs`).
final class WireOut {
    private(set) var data = Data()

    @discardableResult func u8(_ v: UInt8) -> WireOut { data.append(v); return self }
    @discardableResult func u32(_ v: UInt32) -> WireOut { withUnsafeBytes(of: v.littleEndian) { data.append(contentsOf: $0) }; return self }
    @discardableResult func i64(_ v: Int64) -> WireOut { withUnsafeBytes(of: v.littleEndian) { data.append(contentsOf: $0) }; return self }
    @discardableResult func f64(_ v: Double) -> WireOut { u64(v.bitPattern) }
    @discardableResult func text(_ v: String) -> WireOut {
        let b = Data(v.utf8)
        u32(UInt32(b.count))
        data.append(b)
        return self
    }
    @discardableResult private func u64(_ v: UInt64) -> WireOut { withUnsafeBytes(of: v.littleEndian) { data.append(contentsOf: $0) }; return self }
}

/// Reads an answer.
final class WireIn {
    private let data: [UInt8]
    private var at = 0

    private init(_ data: Data) { self.data = [UInt8](data) }

    static func answer(_ bytes: Data) throws -> WireIn {
        let r = WireIn(bytes)
        if r.u8() != 0 { throw CoreError(message: r.text()) }
        return r
    }

    private func take(_ n: Int) -> ArraySlice<UInt8> {
        guard at + n <= data.count else { at = data.count; return [] }
        defer { at += n }
        return data[at..<at + n]
    }

    private func le(_ n: Int) -> UInt64 {
        let s = take(n)
        guard s.count == n else { return 0 }
        return s.enumerated().reduce(UInt64(0)) { $0 | (UInt64($1.element) << (8 * UInt64($1.offset))) }
    }

    func u8() -> UInt8 { UInt8(le(1)) }
    func u32() -> UInt32 { UInt32(le(4)) }
    func i64() -> Int64 { Int64(bitPattern: le(8)) }
    func f64() -> Double { Double(bitPattern: le(8)) }
    func text() -> String {
        let n = Int(u32())
        return String(decoding: take(n), as: UTF8.self)
    }
    func list<T>(_ read: () -> T) -> [T] { (0..<Int(u32())).map { _ in read() } }
}
