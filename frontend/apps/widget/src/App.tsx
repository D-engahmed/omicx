import { PRODUCT_NAME, SUPPORTED_LOCALES, type SupportedLocale } from '@omicx/shared';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import i18n, { normalizeLocale } from './i18n';

export function App() {
  const { t } = useTranslation();
  const [locale, setLocale] = useState<SupportedLocale>(() =>
    normalizeLocale(i18n.resolvedLanguage ?? i18n.language),
  );

  useEffect(() => {
    document.title = `${PRODUCT_NAME} · ${t('documentTitle')}`;
  }, [t]);

  useEffect(() => {
    document.documentElement.lang = locale;
    document.documentElement.dir = locale === 'ar' ? 'rtl' : 'ltr';
  }, [locale]);

  function handleLanguageChange(nextLocale: SupportedLocale) {
    setLocale(nextLocale);
    void i18n.changeLanguage(nextLocale);
  }

  return (
    <div className="widget-page">
      <div className="widget-waves" aria-hidden="true">
        <svg
          className="widget-wave widget-wave-back"
          viewBox="0 0 1440 640"
          preserveAspectRatio="none"
          focusable="false"
          aria-hidden="true"
        >
          <path d="M-160 310C120 180 340 300 600 250C880 196 1110 84 1620 190L1620 720L-160 720Z" />
        </svg>
        <svg
          className="widget-wave widget-wave-mid"
          viewBox="0 0 1440 640"
          preserveAspectRatio="none"
          focusable="false"
          aria-hidden="true"
        >
          <path d="M-160 410C160 300 380 430 680 340C940 262 1230 280 1620 150L1620 720L-160 720Z" />
        </svg>
        <svg
          className="widget-wave widget-wave-front"
          viewBox="0 0 1440 640"
          preserveAspectRatio="none"
          focusable="false"
          aria-hidden="true"
        >
          <path d="M-160 500C190 392 460 510 760 430C1030 358 1280 410 1620 330L1620 720L-160 720Z" />
        </svg>
      </div>
      <section className="widget-shell" aria-labelledby="widget-title" data-testid="widget-shell">
        <header className="widget-header">
          <div className="widget-brand-lockup">
            <img
              className="widget-logo"
              src="/brand/omicx-symbol-primary-color.svg"
              alt=""
              aria-hidden="true"
              width={34}
              height={34}
            />
            <div>
              <p className="widget-brand">
                {PRODUCT_NAME} · {t('brand')}
              </p>
              <p className="widget-stage">{t('stageLabel')}</p>
            </div>
          </div>

          <fieldset className="language-switcher">
            <legend className="sr-only">{t('languageLabel')}</legend>
            {SUPPORTED_LOCALES.map((code) => (
              <button
                key={code}
                type="button"
                lang={code}
                dir={code === 'ar' ? 'rtl' : 'ltr'}
                className={locale === code ? 'language-button is-active' : 'language-button'}
                aria-pressed={locale === code}
                onClick={() => handleLanguageChange(code)}
              >
                {t(code === 'en' ? 'languageEnglish' : 'languageArabic')}
              </button>
            ))}
          </fieldset>
        </header>

        <main className="widget-main">
          <p className="eyebrow">{PRODUCT_NAME}</p>
          <h1 id="widget-title">{t('heading')}</h1>
          <p className="widget-description">{t('description')}</p>

          <aside className="status-card" aria-label={t('statusLabel')}>
            <span className="status-dot" aria-hidden="true" />
            <div>
              <h2>{t('statusLabel')}</h2>
              <p>{t('statusBody')}</p>
            </div>
          </aside>
        </main>

        <footer className="widget-footer">
          <span>{t('footerNote')}</span>
        </footer>
      </section>
    </div>
  );
}
