import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "Baize — NTFS Recovery Agent",
  description: "AI-guided NTFS disk recovery",
};

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode;
}>) {
  return (
    <html lang="zh-CN">
      <body>{children}</body>
    </html>
  );
}
