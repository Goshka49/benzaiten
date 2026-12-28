//! `--watch`: converts again each time a file changes.

use std::path::Path;
use std::time::Instant;

use anyhow::{bail, Result};

use super::{say, Args, Job, Output, Run};
use crate::watch::{self, Outputs, Stamps, Watcher};
use crate::{compile, shown};

/// A document, and the files that it depends on.
struct Watched<'j> {
    job: &'j Job,
    watcher: Watcher,
}

impl Watched<'_> {
    fn convert(&mut self, run: &mut Run, outputs: &Outputs) {
        let start = Instant::now();
        let options = run.options.clone();
        let convert = || run.convert(self.job);
        let result = self
            .watcher
            .record(&options, &self.job.inputs, outputs, convert);
        match (result, &self.job.output) {
            (Ok(()), Output::File(path)) => {
                let time = start.elapsed().as_secs_f64();
                say(&format!("{} written ({time:.1} s)", shown(path)));
            }
            (Ok(()), Output::Standard) => {}
            (Err(err), _) => say(&format!("error: {err:#}")),
        }
    }
}

/// Converts the documents of the command line, then those that change, until the
/// program is stopped.
pub fn run(args: &Args) -> Result<()> {
    let standard = Path::new("-");
    if args.inputs.iter().any(|input| input == standard) {
        bail!("--watch needs files: the standard input, `-`, cannot be read again");
    }
    if args.output.as_deref() == Some(standard) {
        bail!("--watch needs a file or a folder for the PDF: not the standard output, `-`");
    }
    let jobs = super::plan(args)?;
    if let Some(input) = jobs.iter().flat_map(|j| &j.inputs).find(|i| !i.exists()) {
        bail!("input file does not exist: {}", shown(input));
    }
    super::create_output_folder(args)?;
    let mut run = Run::new(args, &jobs);
    let outputs = Outputs::new(jobs.iter().filter_map(|job| match &job.output {
        Output::File(path) => Some(path.as_path()),
        Output::Standard => None,
    }));
    let mut documents: Vec<Watched> = Vec::new();
    for job in &jobs {
        let mut document = Watched {
            job,
            watcher: Watcher::default(),
        };
        // What the cache keeps is only for the last document.
        compile::clear_cache();
        document.convert(&mut run, &outputs);
        documents.push(document);
    }
    let what = match &jobs[..] {
        [job] => job.name.clone(),
        jobs => format!("{} documents", jobs.len()),
    };
    say(&format!("watching {what} (Ctrl+C to stop)"));
    let mut last = documents.len().saturating_sub(1);
    loop {
        let start = Instant::now();
        let mut seen = Stamps::new();
        let mut due = Vec::new();
        for (number, document) in documents.iter_mut().enumerate() {
            if document.watcher.has_changed(&outputs, &mut seen) {
                due.push((number, document));
            }
        }
        let pause = watch::pause(start.elapsed());
        for (number, document) in due {
            if number != last {
                compile::clear_cache();
                last = number;
            }
            document.convert(&mut run, &outputs);
        }
        std::thread::sleep(pause);
    }
}
