const text = document.getElementById("text");
const answer = document.getElementById("answer");
absinthe.state.get().then((saved) => (text.value = saved ?? ""));
text.addEventListener("input", () => absinthe.state.set(text.value));
document.getElementById("count").addEventListener("click", async () => {
  answer.textContent = (await absinthe.post(text.value)) ?? "no answer";
});
text.addEventListener("contextmenu", async (event) => {
  if ((await absinthe.contextMenu(["Clear the notes"], event)) === 0) {
    text.value = "";
    absinthe.state.set("");
  }
});
