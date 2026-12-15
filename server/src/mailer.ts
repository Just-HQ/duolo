// Sending mail: over SMTP when `SMTP_URL` is set (any provider: SES, Resend, Aliyun DirectMail…), otherwise printed to
// the log, for development.

import nodemailer from "nodemailer";

export interface Mail {
  to: string;
  subject: string;
  text: string;
}

export interface Mailer {
  send(mail: Mail): Promise<void>;
}

/** Mail through an SMTP server, `smtps://user:pass@host:465`. */
export class SmtpMailer implements Mailer {
  private readonly transport: nodemailer.Transporter;
  constructor(
    url: string,
    private readonly from: string,
  ) {
    this.transport = nodemailer.createTransport(url);
  }
  async send(mail: Mail) {
    await this.transport.sendMail({ from: this.from, to: mail.to, subject: mail.subject, text: mail.text });
  }
}

/** The mailer the configuration asks for. */
export function createMailer(smtpUrl: string, from: string): Mailer {
  if (!smtpUrl) return new ConsoleMailer();
  if (!from) throw new Error("MAIL_FROM must be set with SMTP_URL");
  return new SmtpMailer(smtpUrl, from);
}

/** 开发用：打印到日志，验证码直接从日志里看。 */
export class ConsoleMailer implements Mailer {
  async send(mail: Mail) {
    console.log(`[mail] to=${mail.to} subject=${JSON.stringify(mail.subject)}\n${mail.text}`);
  }
}

/** 测试用：记下发出的邮件。 */
export class MemoryMailer implements Mailer {
  readonly sent: Mail[] = [];
  async send(mail: Mail) {
    this.sent.push(mail);
  }
}
