// Runs once when the server starts: starts the scheduled menu refresh (set POTHOLE_SCHEDULER=off
// to leave it off, e.g. when a second server shares the database).
export async function register() {
  if (process.env.NEXT_RUNTIME === "nodejs" && process.env.POTHOLE_SCHEDULER !== "off") {
    const { startScheduler } = await import("./server/scheduler");
    startScheduler();
  }
}
