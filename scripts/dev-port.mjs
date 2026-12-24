// The desktop shell, Vite, and the debug origin check must share one address.
// 5173 is preferred; when it is taken, the next free port on 127.0.0.1 is used.
import net from "node:net";

export const DEV_PORT_ENV = "LETTAI_DEV_PORT";
export const PREFERRED_DEV_PORT = 5173;
const PORT_ATTEMPTS = 32;

/** A TCP port, or null when the text is not one. */
export function parseDevPort(value) {
  if (typeof value !== "string" || !/^[0-9]+$/.test(value.trim())) return null;
  const port = Number(value);
  return port >= 1 && port <= 65535 ? port : null;
}

export function devServerUrl(port) {
  return `http://127.0.0.1:${port}`;
}

/** Put the chosen dev URL after other Tauri config, and before Cargo's `--`. */
export function devServerArguments(args, port) {
  const config = JSON.stringify({ build: { devUrl: devServerUrl(port) } });
  const separator = args.indexOf("--");
  const head = separator < 0 ? args : args.slice(0, separator);
  const tail = separator < 0 ? [] : args.slice(separator);
  return [...head, "--config", config, ...tail];
}

export function isPortFree(port) {
  return new Promise((resolve) => {
    const server = net.createServer();
    server.unref();
    server.once("error", () => resolve(false));
    server.listen({ port, host: "127.0.0.1", exclusive: true }, () => {
      server.close(() => resolve(true));
    });
  });
}

/**
 * The port Vite and `build.devUrl` will share.
 * `LETTAI_DEV_PORT` pins one port. Otherwise the first free port from 5173 is used.
 */
export async function chooseDevPort(env = process.env, isFree = isPortFree) {
  const pinned = env[DEV_PORT_ENV];
  if (pinned !== undefined && pinned !== "") {
    const port = parseDevPort(pinned);
    if (port === null) throw new Error(`${DEV_PORT_ENV} must be a TCP port, not ${JSON.stringify(pinned)}`);
    if (!(await isFree(port))) throw new Error(`${DEV_PORT_ENV} ${port} is already in use`);
    return port;
  }
  for (let offset = 0; offset < PORT_ATTEMPTS; offset += 1) {
    const port = PREFERRED_DEV_PORT + offset;
    if (await isFree(port)) return port;
  }
  throw new Error(`No free dev port from ${PREFERRED_DEV_PORT} through ${PREFERRED_DEV_PORT + PORT_ATTEMPTS - 1}`);
}
