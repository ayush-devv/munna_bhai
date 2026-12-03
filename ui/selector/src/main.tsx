import React from "react";
import ReactDOM from "react-dom/client";
import { RegionCanvas } from "./RegionCanvas";
import "./styles.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <RegionCanvas />
  </React.StrictMode>,
);
