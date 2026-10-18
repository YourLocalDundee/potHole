// potHole's web page as plain files, for the Bun server on minime (deploy/bun/server.ts): the same App as the
// phone and the old Next page, calling the API on the server it came from. Built with `npm run build:web`.
import { createRoot } from "react-dom/client";
import App from "@/components/App";
import UpdateBar from "./UpdateBar";
import "@/app/globals.css";

createRoot(document.getElementById("root")!).render(<><App /><UpdateBar /></>);
