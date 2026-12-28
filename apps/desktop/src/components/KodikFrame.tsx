import { useEffect, useRef } from "react";

interface Props {
  src: string;
  onStarted: () => void;
  onTime: (sec: number, duration: boolean) => void;
  onPause: () => void;
  onEnd: () => void;
}

export function KodikFrame(props: Props) {
  const frame = useRef<HTMLIFrameElement>(null);
  const callbacks = useRef(props);
  callbacks.current = props;
  useEffect(() => {
    const origin = new URL(props.src).origin;
    let ended = false;
    const message = (event: MessageEvent) => {
      if (event.source !== frame.current?.contentWindow || event.origin !== origin) return;
      const { key, value } = event.data ?? {};
      if (key === "kodik_player_video_started" || key === "kodik_player_play") callbacks.current.onStarted();
      if (key === "kodik_player_pause") callbacks.current.onPause();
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
  }, [props.src]);
  return <iframe ref={frame} title="Kodik" src={props.src}
    className="absolute inset-0 h-full w-full border-0 bg-black"
    sandbox="allow-scripts allow-same-origin allow-presentation"
    allow="autoplay; fullscreen; picture-in-picture" allowFullScreen />;
}
