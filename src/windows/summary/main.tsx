import React from 'react';
import ReactDOM from 'react-dom/client';
import { SummaryApp } from './SummaryApp';
import '@/index.css';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <SummaryApp />
  </React.StrictMode>,
);
