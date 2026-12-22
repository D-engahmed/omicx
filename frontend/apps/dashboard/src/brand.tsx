type BrandTone = 'primary' | 'reversed';

const horizontalLogo: Record<BrandTone, string> = {
  primary: '/brand/omicx-horizontal-primary-color.svg',
  reversed: '/brand/omicx-horizontal-reversed-white.svg',
};

const symbolLogo: Record<BrandTone, string> = {
  primary: '/brand/omicx-symbol-primary-color.svg',
  reversed: '/brand/omicx-symbol-reversed-white.svg',
};

export function BrandLogo({
  tone = 'primary',
  className,
  decorative = false,
}: {
  tone?: BrandTone;
  className?: string;
  decorative?: boolean;
}) {
  return (
    <img
      className={className ? `brand-logo ${className}` : 'brand-logo'}
      src={horizontalLogo[tone]}
      alt={decorative ? '' : 'OMICX'}
      width={134}
      height={25}
      draggable={false}
    />
  );
}

export function BrandSymbol({
  tone = 'primary',
  className,
  decorative = false,
}: {
  tone?: BrandTone;
  className?: string;
  decorative?: boolean;
}) {
  return (
    <img
      className={className ? `brand-symbol ${className}` : 'brand-symbol'}
      src={symbolLogo[tone]}
      alt={decorative ? '' : 'OMICX'}
      width={36}
      height={36}
      draggable={false}
    />
  );
}
