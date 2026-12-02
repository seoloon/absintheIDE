import { Workbench } from "./workbench/Workbench";

const windowLabel = new URLSearchParams(location.search).get("window") ?? "main";

export default function App() {
  return <Workbench windowLabel={windowLabel} />;
}
