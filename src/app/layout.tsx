import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "potHole",
  description: "Compare dispensary prices inside the area you choose",
};

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html lang="en">
      <body>{children}</body>
    </html>
  );
}
