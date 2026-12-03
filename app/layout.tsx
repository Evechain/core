import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Evechain Explorer",
  description:
    "Evechain Explorer connecting to the authoritative Rust node runtime, Web4 network, and Vector Language verifier.",
  openGraph: {
    title: "Evechain Explorer",
    description:
      "Evechain Explorer for the authoritative Rust protocol core, BFT consensus network, and Vector Language.",
  },
};

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="en">
      <body className="min-h-screen bg-slate-50 text-slate-900 antialiased selection:bg-blue-100 selection:text-slate-900">
        {children}
      </body>
    </html>
  );
}
