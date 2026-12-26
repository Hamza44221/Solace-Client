import { useEffect } from 'react';

export function Atmosphere() {
  useEffect(() => {
    const root = document.documentElement;
    function updateActivity() {
      root.dataset.atmospherePaused = String(document.hidden || !document.hasFocus());
    }

    updateActivity();
    window.addEventListener('focus', updateActivity);
    window.addEventListener('blur', updateActivity);
    document.addEventListener('visibilitychange', updateActivity);
    return () => {
      delete root.dataset.atmospherePaused;
      window.removeEventListener('focus', updateActivity);
      window.removeEventListener('blur', updateActivity);
      document.removeEventListener('visibilitychange', updateActivity);
    };
  }, []);

  return (
    <div className="bg-atmosphere -z-10" aria-hidden="true">
      <div className="atmosphere-curtain" />
      <div className="atmosphere-curtain atmosphere-curtain-teal" />
      <div className="atmosphere-dust" />
      <div className="atmosphere-dust atmosphere-dust-far" />
      <div className="atmosphere-finish" />
    </div>
  );
}
