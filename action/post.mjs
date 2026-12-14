import * as path from "node:path";
import {
  getState,
  LOGS_DIR,
  DECAY_PID_KEY,
  MAX_LOG_BYTES,
  isProcessRunning,
  parsePid,
  readLogTail,
  sleep,
} from "./util.mjs";

// The post step runs after the job result is known. It must never fail the job.
async function stopServer(pid) {
  console.log(`Turbo Cache Server will be stopped on pid: ${pid}`);

  if (!isProcessRunning(pid)) {
    console.log(`Process ${pid} is not running. It may have already exited.`);
    return;
  }

  try {
    process.kill(pid, "SIGTERM");

    const maxProcessCheckAttempts = 20;
    const sleepTimeInMills = 500;
    let killCounter = 0;
    while (isProcessRunning(pid)) {
      if (killCounter >= maxProcessCheckAttempts) {
        console.error("Taking too long to stop. Killing it directly");
        process.kill(pid, "SIGKILL");
        break;
      }
      console.log(`Server is shutting down. Waiting ${sleepTimeInMills}ms...`);
      await sleep(sleepTimeInMills);
      killCounter = killCounter + 1;
    }
  } catch (err) {
    switch (err.code) {
      case "ESRCH": {
        console.log(`Process ${pid} no longer exists. Skipping kill.`);
        break;
      }
      case "EPERM": {
        console.log(`::warning::Permission denied to kill process ${pid}.`);
        break;
      }
      default: {
        console.log(`::warning::Could not stop process ${pid}: ${err.message}`);
      }
    }
  }
}

function printLogs() {
  // Output the logs as-is to debug Turborepo remote cache API calls.
  // Logs are written on a "{crate_name}.log" file
  const logFile = path.resolve(LOGS_DIR, "decay.log");
  console.log(`Reading Turbo Cache Server logs from ${logFile}`);
  try {
    const log = readLogTail(logFile);
    if (log === null) {
      console.log(`::warning::Log file ${logFile} does not exist.`);
      return;
    }
    if (log.truncated) {
      console.log(`Log file is large. Showing the last ${MAX_LOG_BYTES} bytes.`);
    }
    console.log(log.text);
  } catch (err) {
    console.log(`::warning::Could not read log file ${logFile}: ${err.message}`);
  }
}

const pid = parsePid(getState(DECAY_PID_KEY));

if (pid === null) {
  console.log(
    `::warning::${DECAY_PID_KEY} state is missing or invalid. The server did not start, so there is nothing to stop.`,
  );
} else {
  await stopServer(pid);
}

printLogs();

process.exit(0);
