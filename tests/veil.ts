// Only injected by tests/pside.json. No real files, model or network needed.
export const tab = {
    Veil: {
        async requireFile(_input: Blob, name: string) {
            if (name.endsWith("rejected.png")) throw new Error("Image declined by Veil.");
        },
    },
};
