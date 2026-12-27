import { useEffect, useRef } from "react";

export function kodikPlayerUrl(link: string | null | undefined, position: number) {
  if (!link) return null;
  try {
    const url = new URL(link, "https://kodikplayer.com");
    if (url.hostname !== "kodikplayer.com" || url.username || url.password || url.port ||
        !["http:", "https:"].includes(url.protocol) || !/^\/(seria|serial|video)\//.test(url.pathname)) return null;
    url.protocol = "https:";
    url.searchParams.set("only_episode","true");
    url.searchParams.set("hide_selectors","true");
    if (position > 0) url.searchParams.set("start_from",String(Math.floor(position)));
    return url.href;
  } catch { return null; }
}

interface Props {
  src: string;
  onStarted: () => void;
  onTime: (sec: number, duration: boolean) => void;
  onEnd: () => void;
}

export function KodikFrame(props: Props) {
  const frame = useRef<HTMLIFrameElement>(null);
  const callbacks = useRef(props);
  callbacks.current = props;
  useEffect(() => {
    let ended = false;
    const message = (event: MessageEvent) => {
      if (event.source !== frame.current?.contentWindow || event.origin !== "https://kodikplayer.com") return;
      const { key, value } = event.data ?? {};
      if (key === "kodik_player_video_started" || key === "kodik_player_play") callbacks.current.onStarted();
      if (key === "kodik_player_video_ended" && !ended) {
        ended = true;
        callbacks.current.onEnd();
      }
      if ((key === "kodik_player_time_update" || key === "kodik_player_duration_update") &&
          Number.isFinite(value) && value >= 0) {
        callbacks.current.onTime(value, key === "kodik_player_duration_update");
      }
    };
    window.addEventListener("message", message);
    return () => window.removeEventListener("message", message);
  }, []);
  return <iframe ref={frame} title="Kodik" src={props.src}
    className="absolute inset-0 h-full w-full border-0 bg-black"
    sandbox="allow-scripts allow-same-origin allow-presentation"
    allow="autoplay; fullscreen; picture-in-picture" allowFullScreen />;
}
