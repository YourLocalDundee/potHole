// next/server for the phone app: the routes only use connection(), which tells Next a route can't
// be built ahead of time. Nothing is built ahead of time on the phone.
export async function connection() {}
