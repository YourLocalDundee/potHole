package com.pothole.app

/**
 * libpothole.so (rs/crates/ffi), one call per action. Each takes and gives the plain bytes [Wire] reads and writes;
 * every answer starts with 0, or 1 and an error message.
 */
object Core {
    init {
        System.loadLibrary("pothole")
    }

    /** Opens the state files kept in [filesDir]; gives the states on the phone. */
    @JvmStatic external fun open(filesDir: String): ByteArray

    /** [open] for a background job: the state files are opened but none is read into memory. */
    @JvmStatic external fun openQuiet(filesDir: String): ByteArray

    /** One byte: 0 when the app has left the screen (the state files' pages are let go), 1 when it's back (the last
     *  search's state is read in again). Off the screen's thread. */
    @JvmStatic external fun rest(request: ByteArray): ByteArray

    /** The state's outline and cameras for the map (`Phone::layers`). */
    @JvmStatic external fun layers(): ByteArray

    /** The states on the phone ([readStates]). */
    @JvmStatic external fun states(): ByteArray

    /** Checks and keeps a downloaded state file; gives the states on the phone. */
    @JvmStatic external fun importState(path: String): ByteArray

    /** One search: the request [Search.request] writes, the answer [Search.read] reads. */
    @JvmStatic external fun search(request: ByteArray): ByteArray

    /** Places matching typed text (Photon, or zippopotam.us for a ZIP), fetched by Rust ([readPlaces]). */
    @JvmStatic external fun places(request: ByteArray): ByteArray

    /** The state a point is in (latitude, longitude): the state on the phone that holds it, else Photon's reverse
     *  lookup; "" when none. Off the screen's thread. */
    @JvmStatic external fun stateAt(request: ByteArray): ByteArray

    /** Starts reading in the state on the phone that holds a point (latitude, longitude), for the search to come. */
    @JvmStatic external fun warm(request: ByteArray): ByteArray

    /** A product page: the item, every store's price for it, look-alikes (`screens.rs`, `Phone::product`). */
    @JvmStatic external fun product(request: ByteArray): ByteArray

    /** A store's page: hours, contact, license, deals, sources and events (`screens.rs`, `Phone::store_page`). */
    @JvmStatic external fun store(request: ByteArray): ByteArray

    /** Suggestions for the "What?" box: the typed text in, a count and texts out (`Phone::suggest`). */
    @JvmStatic external fun suggest(request: ByteArray): ByteArray

    /** The last search's stores' deals, filtered (`Phone::deals`). */
    @JvmStatic external fun deals(request: ByteArray): ByteArray

    /** The Reports screen's numbers (`Phone::reports`). */
    @JvmStatic external fun reports(request: ByteArray): ByteArray

    /** One operation on the phone's own data: settings, cart, saved searches, alerts, trips (`Phone::profile_op`). */
    @JvmStatic external fun profile(request: ByteArray): ByteArray

    /** The route through the cart's stores, asked of the routing server: call it off the screen's thread (`Phone::trip`). */
    @JvmStatic external fun trip(request: ByteArray): ByteArray

    /** Brings the state files up to date from the server, or adds states ([updateRequest], [readUpdate]); the saved
     *  searches' alerts run again after. Downloads: call it off the screen's thread (`Phone::update_answer`). */
    @JvmStatic external fun update(request: ByteArray): ByteArray

    /** What the running update is doing ("" when none runs), as one text. Safe on the screen's thread. */
    @JvmStatic external fun updateProgress(): ByteArray

    /** One slice of the phone's own refresh from the sources, for when minime can't be reached: the seconds it may take;
     *  the answer says each state's progress and whether more is to go. Off the screen's thread (`Phone::backup_done`). */
    @JvmStatic external fun backup(request: ByteArray): ByteArray

    /** What the phone's own refresh is doing ("" when none runs). Safe on the screen's thread. */
    @JvmStatic external fun backupProgress(): ByteArray

    /** The price trackers (`trackers`): 1 list, 3 a page, 4 remove, 5 reset baseline; 2 make, 6 count again, 7 items, 8 add a
     *  store to a list count prices, so call those off the screen's thread. */
    @JvmStatic external fun trackers(request: ByteArray): ByteArray

    /** A drawn outline ([ringRequest]) as one whole shape, crossings resolved and gaps filled ([readRing]). */
    @JvmStatic external fun shape(line: ByteArray): ByteArray

    /** The circle a pin (latitude, longitude, miles) makes, for the map ([readRing]). */
    @JvmStatic external fun circle(pin: ByteArray): ByteArray

}
