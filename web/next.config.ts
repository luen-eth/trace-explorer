import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // The container image builds from .next/standalone (see web/README.md).
  output: "standalone",
  reactStrictMode: true,
  poweredByHeader: false,
};

export default nextConfig;
