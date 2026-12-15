import React, { Component, type ReactNode } from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { desktop } from "./desktop";
import "./App.css";

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  error: Error | null;
}

class ErrorBoundary extends Component<Props, State> {
  constructor(props: Props) {
    super(props);
    this.state = { hasError: false, error: null };
  }

  static getDerivedStateFromError(error: Error): State {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, errorInfo: React.ErrorInfo) {
    console.error("React ErrorBoundary caught an error:", error, errorInfo);
  }

  render() {
    if (this.state.hasError) {
      return (
        <div style={{ padding: 24, color: "#f87171", background: "#18181b", height: "100vh", fontFamily: "monospace", overflow: "auto" }}>
          <h2 style={{ fontSize: 18, fontWeight: "bold", marginBottom: 12 }}>⚠️ Error en la aplicación:</h2>
          <pre style={{ background: "#09090b", padding: 16, borderRadius: 8, whiteSpace: "pre-wrap", color: "#fca5a5" }}>
            {this.state.error?.toString()}
            {"\n\n"}
            {this.state.error?.stack}
          </pre>
        </div>
      );
    }
    return this.props.children;
  }
}

const root = ReactDOM.createRoot(document.getElementById("root")!);

async function start() {
  const storage = await desktop?.loadStorage();
  root.render(
    <React.StrictMode>
      <ErrorBoundary>
        <App storage={storage} />
      </ErrorBoundary>
    </React.StrictMode>
  );
}

void start().catch((error: unknown) => {
  root.render(
    <main role="alert" style={{ padding: 24, whiteSpace: "pre-wrap", background: "#18181b", minHeight: "100vh" }}>
      No se pudo abrir el almacenamiento de ClipDev.{"\n"}{String(error)}
    </main>,
  );
});
