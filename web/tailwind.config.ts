import type { Config } from "tailwindcss";

const config: Config = {
  content: [
    "./app/**/*.{js,ts,jsx,tsx,mdx}",
    "./components/**/*.{js,ts,jsx,tsx,mdx}",
  ],
  theme: {
    extend: {
      colors: {
        baize: {
          bg: "#d8d8d1",
          canvas: "#ecece5",
          panel: "var(--baize-panel, #f7f7f0)",
          surface: "#ffffff",
          elevated: "#fafaf4",
          border: "#c7c8bd",
          line: "#aeb0a4",
          ink: "#1e211f",
          graphite: "#2e332f",
          muted: "#70756b",
          soft: "#e3e4db",
          accent: "#efff38",
          lime: "#efff38",
          purple: "#9a8cff",
          cyan: "#3aa7a3",
          ok: "#3f8f5e",
          warn: "#b58421",
          err: "#c24a3a",
        },
      },
      boxShadow: {
        console: "0 28px 80px rgba(31, 35, 31, 0.28)",
        card: "0 18px 45px rgba(46, 51, 47, 0.10)",
        insetLine: "inset 0 1px 0 rgba(255, 255, 255, 0.68)",
      },
      borderRadius: {
        console: "2.25rem",
      },
    },
  },
  plugins: [],
};

export default config;
