/// <reference types="vite/client" />

// dither-kit reads process.env.NODE_ENV; Vite replaces it via `define` in vite.config.ts.
declare const process: { env: { NODE_ENV: string } };
