import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown, Sparkles } from "lucide-react";

type Props = {
  en: boolean;
  quality: string;
  speed: number;
  value: string;
  onChange: (value: string) => void;
  open: boolean;
  setOpen: (open: boolean) => void;
};

// Count mat4 convolutions per pixel in the bundled GLSL. Normalize to the
// Restore M pass at 1080p, 1×. Upscaling passes only run above 1.2×.
function estimate(height: number, speed: number, output: number) {
  const scale = output / height;
  const mac = /Macintosh/.test(navigator.userAgent);
  const x2 = scale > 1.2;
  const x4 = scale > 2.4;
  const pixels = (height / 1080) ** 2 * speed;
  const second = x4 ? Math.min(4, (scale / 2) ** 2) : 0;
  const fast = 131 + (x2 ? 131 : 0) + second * 63;
  const restore = mac ? 270 : 550;
  const upscale = x2 ? (mac ? 270 : 534) : 0;
  const detail = restore + upscale + (mac ? 0 : x2 ? 4 * 131 : 131);
  const denoise = upscale + (mac ? 63 : 131) * (x2 ? Math.min(scale, 2) ** 2 : 1);
  const last = second * (mac ? 63 : 131);
  return [0, fast, fast, detail + last, denoise + last].map(n => n * pixels / 131);
}

function outputHeight() {
  return Math.min(window.innerHeight, window.innerWidth * 9 / 16) * window.devicePixelRatio;
}

export function UpscalePicker({ en, quality, speed, value, onChange, open, setOpen }: Props) {
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [output, setOutput] = useState(outputHeight);
  const l = (ru: string, english: string) => en ? english : ru;
  const sourceHeight = Number(quality.match(/(360|480|540|720|1080|1440|2160)p?/i)?.[1]);
  const height = sourceHeight || 1080;
  const load = estimate(height, speed || 1, output);
  const modes = [
    ["off", l("Без обработки", "Original"), l("Показывает исходное видео. Выберите, если воспроизведение тормозит.", "Plays the original video. Use this if playback stutters.")],
    ["mode_a_fast", l("Чёткие линии", "Crisp lines"), l("Подчёркивает контуры и восстанавливает мелкие детали рисунка.", "Sharpens outlines and restores fine details.")],
    ["mode_b_fast", l("Мягкие линии", "Soft lines"), l("Смягчает резкие края и сохраняет плавные линии. Подходит для 720p.", "Softens harsh edges and preserves smooth lines. Good for 720p.")],
    ["mode_a_hq", l("Детализация", "Fine detail"), l("Точнее восстанавливает текстуры и тонкие линии. Требует больше ресурсов видеокарты.", "Restores textures and thin lines with a more demanding GPU filter.")],
    ["mode_c_hq", l("Шумоподавление", "Denoise"), output > height * 1.2
      ? l("Убирает шум и следы сжатия при увеличении старых записей.", "Reduces noise and compression artifacts when enlarging older footage.")
      : l("Сейчас работает восстановление линий. Для подавления шума увеличьте окно или снизьте разрешение видео.", "Only line restoration is active. Enlarge the window or lower the video resolution to enable denoising.")],
  ];
  const selected = Math.max(0, modes.findIndex(([id]) => id === value));
  const active = hover ?? selected;

  useEffect(() => {
    if (!open) return;
    const resize = () => setOutput(outputHeight());
    const outside = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    resize();
    window.addEventListener("resize", resize);
    document.addEventListener("pointerdown", outside);
    return () => {
      window.removeEventListener("resize", resize);
      document.removeEventListener("pointerdown", outside);
    };
  }, [open, setOpen]);

  function close() {
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }
  return <div className="upscale-picker" ref={root}
    onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) setOpen(false); }}
    onKeyDown={e => {
      if (e.key === "Escape" && open) { e.stopPropagation(); close(); }
      if (open && ["ArrowUp", "ArrowDown"].includes(e.key)) {
        e.preventDefault();
        e.stopPropagation();
        const next = (active + (e.key === "ArrowUp" ? -1 : 1) + modes.length) % modes.length;
        root.current?.querySelectorAll<HTMLButtonElement>(".upscale-menu button")[next]?.focus();
      }
    }}>
    <button className="upscale-trigger" ref={trigger} aria-expanded={open}
      title={"Anime4K · " + modes[selected][2]}
      onClick={() => { setHover(null); setOpen(!open); }}>
      <Sparkles size={14} color={selected ? "#80bfff" : undefined} />
      {modes[selected][1]} <ChevronDown size={14} />
    </button>
    {open && <section className="upscale-menu" aria-label="Anime4K">
      <div className="upscale-heading">Anime4K <span>{l("Нагрузка на GPU", "GPU workload")}</span></div>
      {modes.map(([id, name, hint], i) =>
        <button key={id} aria-pressed={i === selected} aria-description={hint}
          onMouseEnter={() => setHover(i)} onMouseLeave={() => setHover(null)} onFocus={() => setHover(i)}
          onClick={() => { onChange(id); close(); }}>
          <Check size={14} opacity={i === selected ? 1 : 0} />{name}
          <span>{i ? "≈ " + load[i].toLocaleString(en ? "en" : "ru", {maximumFractionDigits: 1}) + "×" : "—"}</span>
        </button>)}
      <p key={active} aria-live="polite">{modes[active][2]}</p>
      <small>{!sourceHeight && l("Расчёт для ", "Assuming ")}{height}p · {speed || 1}× · {l("Оценка для 16:9. За 1× приняты «Чёткие линии» в 1080p без увеличения.", "Estimate for 16:9. 1× is Crisp lines at 1080p without scaling.")}</small>
    </section>}
  </div>;
}
