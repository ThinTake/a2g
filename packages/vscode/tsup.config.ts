import { defineConfig } from "tsup";

export default defineConfig({
  entry: ["src/extension.ts"],
  format: ["cjs"],
  dts: false,
  sourcemap: true,
  clean: true,
  external: ["vscode"],
  noExternal: ["@agentbus/core", "fast-json-patch"],
});
