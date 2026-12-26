import '@fontsource/bricolage-grotesque/600.css';
import '@fontsource/nunito/400.css';
import '@fontsource/nunito/600.css';
import './theme/globals.css';

import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { BrowserRouter } from 'react-router-dom';
import { App } from './App';
import { ThemeProvider } from './theme/ThemeProvider';

createRoot(document.getElementById('frame-tb-react-root')!).render(
  <StrictMode>
    <ThemeProvider>
      <BrowserRouter>
        <App />
      </BrowserRouter>
    </ThemeProvider>
  </StrictMode>,
);
