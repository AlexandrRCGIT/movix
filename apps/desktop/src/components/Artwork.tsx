import { useEffect, useRef, useState, type ImgHTMLAttributes } from "react";
import { Film } from "lucide-react";
import { cachedImageUrl } from "../imageCache";

type Props = Omit<ImgHTMLAttributes<HTMLImageElement>, "src"> & {
  src?: string | null;
  fallback?: string | null;
};

export function Artwork({ src, fallback, ...props }: Props) {
  return <ImageAttempts key={JSON.stringify([src, fallback])} src={src} fallback={fallback} {...props} />;
}

function ImageAttempts({ src, fallback, alt = "", ...props }: Props) {
  const [attempt, setAttempt] = useState(0);
  const timer = useRef<number>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const primary = src || fallback;
  // The first GET of a preview can queue server-side conversion.
  const retries = primary?.includes("/api/v1/media/") ? [1000, 2500, 5000] : [900];
  const url = cachedImageUrl(attempt <= retries.length ? primary : fallback !== primary ? fallback : null);
  if (!url || attempt > retries.length + 1) {
    return <span className={(props.className ?? "") + " artwork-empty"} role={alt ? "img" : undefined}
      aria-label={alt || undefined}><Film aria-hidden="true" /></span>;
  }
  const retry = attempt > 0 && url.includes("imgcache") && url.includes("?url=") ? `&retry=${attempt}` : "";
  return <img loading="lazy" {...props} key={attempt} alt={alt} decoding="async" src={url + retry}
    onLoad={e => e.currentTarget.classList.add("loaded")}
    onError={e => {
      e.currentTarget.style.visibility = "hidden";
      timer.current = window.setTimeout(() => setAttempt(attempt + 1), retries[attempt] ?? 0);
    }} />;
}
