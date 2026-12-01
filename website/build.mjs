import { cp, mkdir, realpath, rm } from "node:fs/promises";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = await realpath(fileURLToPath(new URL(".", import.meta.url)));
const output = join(root, "dist");
const previousOutput = await realpath(output).catch((error) => {
  if (error.code === "ENOENT") return null;
  throw error;
});

if (previousOutput && relative(root, previousOutput) !== "dist") {
  throw new Error("The website build directory must be inside the website directory.");
}

await rm(output, { recursive: true, force: true });
await mkdir(output);
await Promise.all(
  ["index.html", "styles.css", "site.js", "assets"].map((entry) =>
    cp(join(root, entry), join(output, entry), { recursive: true }),
  ),
);
