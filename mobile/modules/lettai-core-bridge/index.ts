import {
  requireNativeModule,
  requireNativeView,
  type EventSubscription,
} from "expo";
import type { ViewProps } from "react-native";

export interface CoreEventPayload {
  json: string;
}

export interface LettaiBodyLinkPressEvent {
  nativeEvent: {
    emailId: string;
    index: number;
    token: string;
  };
}

export interface LettaiBodyLoadedEvent {
  nativeEvent: {
    url: string;
  };
}

export interface LettaiBodyErrorEvent {
  nativeEvent: {
    message: string;
  };
}

export interface LettaiBodyViewProps extends ViewProps {
  bodyUrl: string | null;
  darkMode?: boolean;
  bottomInset?: number;
  onLinkPress?: (event: LettaiBodyLinkPressEvent) => void;
  onBodyLoaded?: (event: LettaiBodyLoadedEvent) => void;
  onBodyError?: (event: LettaiBodyErrorEvent) => void;
}

interface LettaiCoreBridgeNativeModule {
  initCore(dataDir?: string | null): Promise<string>;
  shutdownCore(): Promise<string>;
  invoke(command: string, payloadJson: string): Promise<string>;
  copyToClipboard(text: string): void;
  openExternalUrl(url: string): Promise<boolean>;
  previewFile(path: string): Promise<boolean>;
  shareFile(path: string): Promise<boolean>;
  beginBackgroundDrain(timeoutSeconds: number): Promise<void>;
  addListener(
    eventName: "onCoreEvent",
    listener: (event: CoreEventPayload) => void,
  ): EventSubscription;
}

const nativeModule =
  requireNativeModule<LettaiCoreBridgeNativeModule>("LettaiCoreBridge");

export const LettaiBodyView =
  requireNativeView<LettaiBodyViewProps>("LettaiCoreBridge");

export async function initCore(dataDir?: string | null): Promise<string> {
  return nativeModule.initCore(dataDir ?? null);
}

export async function shutdownCore(): Promise<string> {
  return nativeModule.shutdownCore();
}

export async function invokeRaw(
  command: string,
  payloadJson = "{}",
): Promise<string> {
  return nativeModule.invoke(command, payloadJson);
}

export function copyToClipboard(text: string): void {
  nativeModule.copyToClipboard(text);
}

export async function openExternalUrl(url: string): Promise<boolean> {
  return nativeModule.openExternalUrl(url);
}

export async function previewFile(path: string): Promise<boolean> {
  return nativeModule.previewFile(path);
}

export async function shareFile(path: string): Promise<boolean> {
  return nativeModule.shareFile(path);
}

export async function beginBackgroundDrain(
  timeoutSeconds = 12,
): Promise<void> {
  return nativeModule.beginBackgroundDrain(timeoutSeconds);
}

export function subscribeCoreEvents(
  listener: (json: string) => void,
): EventSubscription {
  return nativeModule.addListener("onCoreEvent", (event) => {
    listener(event.json);
  });
}
