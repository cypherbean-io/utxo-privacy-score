const { invoke } = window.__TAURI__.core;

const address = document.querySelector("#address");
const answer = document.querySelector("#answer");

document.querySelector("#connect").addEventListener("click", async () => {
  answer.textContent = await invoke("connect", { address: address.value });
});
