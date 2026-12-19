// Route view name -> render(ctx). Every view in lib/route.js has an entry (checked in tests).

import { html } from "../lib/html.js";
import { empty } from "./parts.js";
import * as repos from "./repos.js";
import * as events from "./events.js";
import * as prs from "./prs.js";
import * as pr from "./pr.js";
import * as issues from "./issues.js";
import * as issue from "./issue.js";
import * as issuenew from "./issuenew.js";
import * as branches from "./branches.js";
import * as code from "./code.js";
import * as commits from "./commits.js";
import * as stats from "./stats.js";
import * as search from "./search.js";
import * as settings from "./settings.js";

export const VIEWS = {
  repos: repos.render,
  events: events.render,
  prs: prs.render,
  pr: pr.render,
  issues: issues.render,
  issue: issue.render,
  issuenew: issuenew.render,
  branches: branches.render,
  tree: code.renderTree,
  blob: code.renderBlob,
  commits: commits.renderCommits,
  commit: commits.renderCommit,
  compare: commits.renderCompare,
  stats: stats.render,
  search: search.render,
  settings: settings.render,
  // "repo" redirects in app.js before rendering; this is only a fallback.
  repo: () => ({ title: "", body: html`` }),
  notfound: () => ({ title: "not found", body: empty("not found") }),
};
