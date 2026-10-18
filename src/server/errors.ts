// A server error as a JSON reply with the reason, instead of an empty "500 Internal Server Error".

/** The reply for an unexpected error in an API route. The database being down gets a plain message. */
export function serverError(e: unknown, what: string): Response {
  const err = e as { message?: string; code?: string };
  console.error(`${what} failed:`, e);
  const down = err.code === "ECONNREFUSED" || /ECONNREFUSED|Connection terminated|the database system is starting up/i.test(err.message ?? "");
  const error = down
    ? `${what} failed: the database isn't running or can't be reached (${err.message ?? err.code})`
    : `${what} failed: ${err.message ?? String(e)}`;
  return Response.json({ error }, { status: down ? 503 : 500 });
}
