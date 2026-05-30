import type { NextConfig } from "next";

const API_PORT = process.env.BAIZE_WEB_PORT ?? "3847";

const nextConfig: NextConfig = {
  output: "export",
  trailingSlash: true,
  images: { unoptimized: true },
  async rewrites() {
    if (process.env.NODE_ENV === "development") {
      return [
        {
          source: "/api/:path*",
          destination: `http://127.0.0.1:${API_PORT}/api/:path*`,
        },
      ];
    }
    return [];
  },
};

export default nextConfig;
