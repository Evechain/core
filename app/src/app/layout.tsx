import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Evechain Explorer — Public Network Explorer",
  description:
    "A public, read-only explorer for Evechain. Inspect network identity, infrastructure, Spaces, Regions, wallets, tokens, Web4 records, canonical events and verification evidence.",
  openGraph: {
    title: "Evechain Explorer",
    description:
      "Observe and independently inspect public Evechain network state and canonical activity.",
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
      <body className="min-h-screen bg-[#F5F7FB] text-slate-900 antialiased selection:bg-blue-100 selection:text-slate-900">
        {children}
      </body>
    </html>
  );
}
