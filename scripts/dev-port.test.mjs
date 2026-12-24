import { expect, test } from "bun:test";
import { chooseDevPort, devServerArguments, devServerUrl, parseDevPort } from "./dev-port.mjs";

test("a dev port is an integer from 1 through 65535", () => {
  expect(parseDevPort("5173")).toBe(5173);
  expect(parseDevPort(" 80 ")).toBe(80);
  expect(parseDevPort("0")).toBeNull();
  expect(parseDevPort("65536")).toBeNull();
  expect(parseDevPort("5173abc")).toBeNull();
  expect(parseDevPort("")).toBeNull();
});

test("the chosen URL is inserted before Cargo arguments and overrides the config file", () => {
  expect(devServerUrl(5174)).toBe("http://127.0.0.1:5174");
  expect(devServerArguments(
    ["dev", "--config", "{\"identifier\":\"dev\"}", "--", "--no-default-features"],
    5174,
  )).toEqual([
    "dev",
    "--config",
    "{\"identifier\":\"dev\"}",
    "--config",
    "{\"build\":{\"devUrl\":\"http://127.0.0.1:5174\"}}",
    "--",
    "--no-default-features",
  ]);
});

test("5173 is kept when it is free, and the next free port is used when it is not", async () => {
  const taken = new Set([5173, 5174]);
  expect(await chooseDevPort({}, async (port) => !taken.has(port))).toBe(5175);
  expect(await chooseDevPort({}, async () => true)).toBe(5173);
});

test("LETTAI_DEV_PORT pins a free port and rejects a bad or busy one", async () => {
  expect(await chooseDevPort({ LETTAI_DEV_PORT: " 4321 " }, async () => true)).toBe(4321);
  await expect(chooseDevPort({ LETTAI_DEV_PORT: "nope" }, async () => true)).rejects.toThrow("TCP port");
  await expect(chooseDevPort({ LETTAI_DEV_PORT: "5173" }, async () => false)).rejects.toThrow("already in use");
  await expect(chooseDevPort({}, async () => false)).rejects.toThrow("No free dev port");
});
