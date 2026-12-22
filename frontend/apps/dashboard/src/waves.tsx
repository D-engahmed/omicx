export type WaveVariant = 'light' | 'dark';

/**
 * Decorative layered SVG waves used behind public, auth, and workspace
 * surfaces. The motion is transform-only (compositor friendly) and is disabled
 * in waves.css when the visitor prefers reduced motion.
 */
export function WaveBackdrop({
  variant = 'light',
  className,
}: {
  variant?: WaveVariant;
  className?: string;
}) {
  const classes = ['wave-backdrop', `wave-backdrop-${variant}`, className]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={classes} aria-hidden="true">
      <svg
        className="wave-layer wave-layer-back"
        viewBox="0 0 1440 640"
        preserveAspectRatio="none"
        focusable="false"
        aria-hidden="true"
      >
        <path d="M-160 310C120 180 340 300 600 250C880 196 1110 84 1620 190L1620 720L-160 720Z" />
      </svg>
      <svg
        className="wave-layer wave-layer-mid"
        viewBox="0 0 1440 640"
        preserveAspectRatio="none"
        focusable="false"
        aria-hidden="true"
      >
        <path d="M-160 410C160 300 380 430 680 340C940 262 1230 280 1620 150L1620 720L-160 720Z" />
      </svg>
      <svg
        className="wave-layer wave-layer-front"
        viewBox="0 0 1440 640"
        preserveAspectRatio="none"
        focusable="false"
        aria-hidden="true"
      >
        <path d="M-160 500C190 392 460 510 760 430C1030 358 1280 410 1620 330L1620 720L-160 720Z" />
      </svg>
      <svg
        className="wave-layer wave-layer-lines"
        viewBox="0 0 1440 640"
        preserveAspectRatio="none"
        focusable="false"
        aria-hidden="true"
      >
        <path d="M-160 382C160 272 400 394 700 314C980 240 1240 254 1620 132" />
        <path d="M-160 454C190 352 458 466 754 388C1026 316 1280 362 1620 282" />
      </svg>
    </div>
  );
}
