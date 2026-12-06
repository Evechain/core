import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Evechain Explorer — Web4 Network Intelligence",
  description:
    "Evechain Explorer with Eve network intelligence for the Web4 Rust protocol core, BFT consensus, Spaces & Regions, Vector economy, vContracts, vLoans, and Vector Language.",
  openGraph: {
    title: "Evechain Explorer — Web4 Network Intelligence",
    description:
      "Evechain Explorer with Eve network intelligence for the Web4 Rust protocol core, BFT consensus, and Vector Language.",
  },
};

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="en">
      <head>
        <link rel="preconnect" href="https://fonts.googleapis.com" />
        <link rel="preconnect" href="https://fonts.gstatic.com" crossOrigin="anonymous" />
        <link
          href="https://fonts.googleapis.com/css2?family=JetBrains+Mono:wght@400;500;600;700&family=Plus+Jakarta+Sans:wght@400;500;600;700&display=swap"
          rel="stylesheet"
        />
      </head>
      <body className="min-h-screen bg-[#F8FAFC] text-[#0F172A] antialiased selection:bg-blue-100 selection:text-slate-900">
        {children}
      </body>
    </html>
  );
}
