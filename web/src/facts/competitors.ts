import manifest from '../../package.json' with { type: 'json' };

export const source = 'https://github.com/loruorg/refercent';
export const checked = '2027-01-01';

interface Offer {
  name: string;
  plan: string;
  price: string;
  limit: string;
  fit: string;
  url: string;
  evidence?: { label: string; url: string };
}

const offers = {
  refercent: {
    name: 'Refercent',
    plan: 'Self-hosted',
    price: 'Your infrastructure and staff time',
    limit: 'No software limit',
    fit: 'Keep referral and payment records in your own PostgreSQL database.',
    url: source,
  },
  rewardful: {
    name: 'Rewardful',
    plan: 'Starter',
    price: '$49',
    limit: '$7,500',
    fit: 'Run one campaign with two team members and unlimited affiliates.',
    url: 'https://www.rewardful.com/pricing',
  },
  firstpromoter: {
    name: 'FirstPromoter',
    plan: 'Starter',
    price: '$49',
    limit: '$5,000',
    fit: 'Use up to three campaigns and connect several billing systems.',
    url: 'https://firstpromoter.com/pricing',
  },
  tolt: {
    name: 'Tolt',
    plan: 'Growth',
    price: '$99',
    limit: '$20,000',
    fit: 'Let the service send payments and collect tax forms.',
    url: 'https://tolt.com/pricing',
  },
  affonso: {
    name: 'Affonso',
    plan: 'Launch',
    price: '€15',
    limit: '$1,000',
    fit: 'Find potential partners through a marketplace and a search tool.',
    url: 'https://affonso.io/pricing',
  },
  dub: {
    name: 'Dub',
    plan: 'Partners Business',
    price: '$90',
    limit: '$2,500 in payouts',
    fit: 'Combine short links with a partner program that sends payouts for you.',
    url: 'https://dub.co/pricing',
    evidence: {
      label: 'Dub pull request 4783',
      url: 'https://github.com/dubinc/dub/pull/4783',
    },
  },
} satisfies Record<string, Offer>;

export type Service = keyof typeof offers;
export type Vendor = Exclude<Service, 'refercent'>;
type Pair = [string, string];
type Row = [string, string, string];
type Selection = [Service, string];
interface Guide {
  title: string;
  description: string;
  columns: Row;
  rows: Row[];
  sources: Service[];
  heading: string;
  paragraphs: string[];
  questions: Pair[];
}

export const vendors = (Object.keys(offers) as Service[]).filter(
  (key): key is Vendor => key !== 'refercent',
);

export const services: Record<Service, Offer> = offers;
export const version = manifest.version;

function pricing(key: Service): string {
  const offer = offers[key];
  if (key === 'refercent') return offer.price;
  return `${offer.price} per month${key === 'affonso' ? ', billed annually' : ''}`;
}

function plan(key: Service): string {
  const offer = offers[key];
  return key === 'refercent' ? `${offer.name} (self-hosted)` : `${offer.name} ${offer.plan}`;
}

function comparison(
  key: Vendor,
  description: string,
  details: Row[],
  heading: string,
  paragraphs: string[],
  questions: Pair[],
): Guide {
  const item = offers[key];
  return {
    title: `Refercent vs ${item.name}`,
    description,
    columns: ['Item', plan('refercent'), plan(key)],
    rows: [
      ['Cost', pricing('refercent'), pricing(key)],
      ['Monthly partner revenue', offers.refercent.limit, item.limit],
      ...details,
    ],
    sources: ['refercent', key],
    heading,
    paragraphs,
    questions,
  };
}

function alternatives(
  key: Vendor,
  description: string,
  selection: Selection[],
  heading: string,
  paragraphs: string[],
  questions: Pair[],
): Guide {
  return {
    title: `${offers[key].name} alternatives`,
    description,
    columns: ['Option', 'Cost', 'When it fits'],
    rows: selection.map(([id, fit]) => [plan(id), pricing(id), fit]),
    sources: [key, ...selection.map(([id]) => id)],
    heading,
    paragraphs,
    questions,
  };
}

export const comparisons: Record<Vendor, Guide> = {
  rewardful: comparison(
    'rewardful',
    'Choose Rewardful for a hosted campaign with bulk payouts. Choose Refercent to run your own database and track both Stripe and Turmite sales.',
    [
      [
        'Attribution',
        'First or last eligible click, partner codes and coupons',
        'First or last touch and coupons',
      ],
      [
        'Partner access',
        'Public applications or personal invitations',
        'Private campaigns start on Growth',
      ],
      ['Payouts', 'Send funds separately, then record the payment', 'PayPal and Wise bulk payouts'],
    ],
    'When two partners refer the same buyer',
    [
      'A buyer reads a review on Monday and follows a second link on Friday. Both services let you choose which click gets credit. Decide this before partners start sharing links.',
      'In Refercent, a valid partner code or coupon can take priority over a click for a new customer. For a returning customer, an existing referral takes priority. The sale record keeps the rule and the clicks that the system considered.',
      'Rewardful is a better fit if a small team wants to pay a long list of partners through PayPal or Wise. Its entry plan includes both bulk payment options.',
    ],
    [
      [
        'Does Rewardful charge a share of sales?',
        'Rewardful lists a 0% transaction fee on affiliate revenue. Its subscription price depends on that revenue.',
      ],
      [
        'Can I use a custom domain on Starter?',
        'Rewardful includes a custom domain and a branded portal from Growth. A self-hosted Refercent installation uses the domain you configure.',
      ],
      [
        'Can a Refercent partner share a coupon without a link?',
        'Yes. Assign the coupon to the partner and send its code with the sale. Confirm that the payment integration sends the same value.',
      ],
      [
        'What happens to clicks outside the referral window?',
        'Refercent excludes expired clicks when it selects the first or last eligible click. A separate code or existing customer record can still identify the partner.',
      ],
      [
        'Which Rewardful plan allows more than one campaign?',
        'Growth includes unlimited campaigns. Check its revenue limit as well as the campaign count before moving up.',
      ],
    ],
  ),
  firstpromoter: comparison(
    'firstpromoter',
    'FirstPromoter includes integrations for Paddle, Chargebee and Recurly. Refercent suits teams that need Stripe and Turmite on their own server.',
    [
      [
        'Billing',
        'Stripe and Turmite, plus a sales API',
        'Stripe, Paddle, Chargebee, Recurly and Braintree',
      ],
      [
        'Commission terms',
        'Percentage or fixed amount, with partner rate overrides',
        'Fixed or percentage rates, including recurring commissions',
      ],
      ['Team', 'Owner, admin, finance and viewer roles', 'Unlimited team members'],
    ],
    'Check who gets credit for renewals',
    [
      'An annual customer can renew after the original browser cookie expires. In Refercent, send the same customer ID with each payment from the same provider. The saved referral connects the renewal to the partner.',
      'A change of billing provider needs a separate test. Refercent keeps Stripe and Turmite customer IDs separate. An identical ID in two payment systems does not link the accounts.',
      'FirstPromoter is a better fit if your subscriptions already run through several of its billing integrations. Its pricing page also lists historical Stripe imports for migrations.',
    ],
    [
      [
        'How many partners fit on FirstPromoter Starter?',
        'Starter allows up to 1,000 affiliates. Business removes that count limit and the three-campaign limit.',
      ],
      [
        'Can I pay a fixed amount for each sale?',
        'Both products support a fixed commission. In Refercent, a percentage set for one partner takes priority over the program rate.',
      ],
      [
        'How can I stop paying after the first year?',
        'Set the Refercent commission period to 12 months. Check the first sale date before you compare an annual renewal with the cutoff.',
      ],
      [
        'Do I need a separate FirstPromoter plan for each colleague?',
        'FirstPromoter lists unlimited team members across its plans. Check campaign and affiliate counts separately.',
      ],
      [
        'Does FirstPromoter provide single sign-on?',
        'Its Enterprise plan lists single sign-on and white labeling. Ask for a quote if your company requires both.',
      ],
    ],
  ),
  tolt: comparison(
    'tolt',
    'Tolt can send partner payments and collect tax forms. Refercent keeps commission records on your server while your team sends the money.',
    [
      [
        'Payments',
        'Record an outside payment with a reference',
        'Automatic payouts for a 2% fee on the amount sent',
      ],
      [
        'Partner onboarding',
        'Applications and individual invitations',
        'Branded portal on your domain, with tax forms',
      ],
      ['Billing systems', 'Stripe and Turmite', 'Stripe, Paddle and Chargebee'],
    ],
    'Calculate the cost of a payout run',
    [
      'Suppose partners bring in $10,000 in a month and earn $2,000. Tolt uses the sales figure to determine the plan. Its automatic payout fee applies to the $2,000 commission total. The fee would be $40, in addition to the subscription.',
      'With self-hosted Refercent, your team chooses a payment service and covers its fees. Allow time to check amounts and enter each payment reference. Keep the receipt from your payment service for reconciliation.',
      'Tolt has an advantage if your team wants one service to handle transfers, W-9 and W-8 forms, and 1099 filing.',
    ],
    [
      [
        'Is a Refercent approval a bank transfer?',
        'No. Approval changes the commission status. Send the money through your payment service and record the transfer separately.',
      ],
      [
        'Which payment methods does Tolt list?',
        'Growth lists PayPal, Wise, bank transfers and wires. Pro adds custom payout methods.',
      ],
      [
        'Can a partner see past payments?',
        'In Refercent, the partner portal shows recorded payouts. The payment service confirms whether a transfer reached the bank.',
      ],
      [
        'Can I delay a commission until the return period ends?',
        'Set a hold period on the Refercent program. The hold delays payout eligibility after a sale.',
      ],
      [
        'How many programs does Tolt Growth include?',
        'Growth includes five programs and ten team seats. Pro lists unlimited programs and twenty seats.',
      ],
    ],
  ),
  affonso: comparison(
    'affonso',
    'Affonso helps you find affiliates. Refercent lets you publish a program directory on your own server and invite partners you already know.',
    [
      [
        'Recruitment',
        'List public programs on your site',
        'Marketplace listing and Discovery Agent',
      ],
      [
        'Private programs',
        'Keep a program out of the directory and invite partners directly',
        'Private programs start on Growth',
      ],
      ['Staff access', 'Separate permissions for finance and program managers', 'One team seat'],
    ],
    'Find partners or bring your own',
    [
      'Choose Affonso when you need to find publishers in a new market. Launch includes a marketplace listing and a base allowance for its Discovery Agent. Check the allowance against the number of searches you expect to run.',
      'For an existing partner network, publish the commission terms in Refercent and share the application page. You can review each application or approve it automatically. A private program can stay out of the directory.',
      'Compare the currencies before you budget. Affonso quotes its subscription in euros and its partner revenue limit in US dollars.',
    ],
    [
      [
        'Can a visitor apply to a public Refercent program?',
        'Yes. Visitors can read the terms without signing in. They sign in and accept those terms to apply.',
      ],
      [
        'Can partners use QR codes?',
        'Both platforms provide QR codes for referral links. Give each print campaign its own tracking label so you can compare results.',
      ],
      [
        'Does Affonso Launch include managed payouts?',
        'Affonso lists managed payouts from Growth. Launch includes tracking and a marketplace listing.',
      ],
      [
        'How do I limit access to a private Refercent program?',
        'Leave public listing off and issue a personal invitation. The recipient signs in with the email address on the invitation.',
      ],
      [
        'Is the Affonso price a monthly contract?',
        'The Launch rate shown here requires annual billing. Check the monthly option on the vendor site if you need a shorter commitment.',
      ],
    ],
  ),
  dub: comparison(
    'dub',
    'Dub Partners sends payouts for a 5% fee. Refercent leaves the payment to you, and its whole source code is public.',
    [
      [
        'Source code',
        'The full application, under the GNU AGPL v3',
        'Dub Links is public. The partner program is not.',
      ],
      [
        'Payouts',
        'Send funds separately, then record the payment',
        'Automatic payouts for a 5% fee on the amount sent',
      ],
      [
        'Sales tracking',
        'Stripe and Turmite webhooks, plus a sales API',
        'Short links with conversion tracking',
      ],
    ],
    'Can you still self-host Dub Partners?',
    [
      'Dub removed the partner program from its public repository in pull request 4783, merged on October 26, 2026. The repository now holds Dub Links, and the self-hosting guide covers that product.',
      'Refercent has one edition. The hosted service runs the code in the public repository with billing turned on. Your own copy has the same partner portal and commission rules, without a program limit.',
      'Dub is a better fit if you want it to pay partners for you. For $2,000 in monthly commissions, Business costs $90 plus a $100 payout fee. With Refercent, you send the $2,000 and pay the charges of your payment service.',
    ],
    [
      [
        'Is Dub open source?',
        'Dub Links is. Its core uses the AGPL and some parts need a commercial license. The partner program is no longer in the public repository.',
      ],
      [
        'What does the Dub payout fee apply to?',
        'It applies to the money you pay partners. Dub lists 5% on Business and Advanced, and 3% on Enterprise.',
      ],
      [
        'What happens at the Dub payout limit?',
        'You cannot send more payouts until the next billing period. Business covers $2,500 a month and Advanced covers $15,000.',
      ],
      [
        'Can I keep my Dub short links?',
        "Yes. Point the short link at the partner's Refercent link. Open it once and check that the landing page receives a click ID.",
      ],
      [
        'Does Refercent charge a payout fee?',
        'No. Refercent records the payment and its reference. Your bank or payment service sets its own charges.',
      ],
    ],
  ),
};

export const otherOptions: Record<Vendor, Guide> = {
  rewardful: alternatives(
    'rewardful',
    'For several campaigns, try FirstPromoter. For automatic payouts, compare Tolt. Refercent gives your team direct access to the referral records.',
    [
      ['firstpromoter', 'Three campaigns with up to 1,000 affiliates'],
      ['refercent', 'A payment ledger you can query on your own server'],
      ['tolt', 'Branded partner access and automatic transfers'],
      ['affonso', 'A marketplace listing for a new program'],
    ],
    'Compare a second campaign before switching',
    [
      'A team with two campaigns and $4,000 in monthly partner revenue fits within the FirstPromoter Starter limits. Rewardful Starter allows one campaign. At $6,000 with a single campaign, the result changes. That volume exceeds the FirstPromoter Starter limit and fits Rewardful Starter.',
      'Count existing links before you move. An old review can keep sending buyers long after a campaign ends. List the links that you control, the ones on partner sites and any coupons that bypass links.',
      'Keep Rewardful if its bulk payment tools already match the way your finance team works. A lower subscription price can disappear into the cost of a manual transfer process.',
    ],
    [
      [
        'What should I export first?',
        'Save a partner list, active codes, customer assignments, outstanding balances and payment receipts. Keep the original IDs so you can compare later refunds.',
      ],
      [
        'Can I keep the old link address?',
        'Only if you control that address or the current service can redirect it. Test a real link from an old publication before asking partners to change theirs.',
      ],
      [
        'How can I test the move without double payments?',
        'Compare sales in a test environment. Choose one ledger for live payouts and set a clear time for the change.',
      ],
      [
        'Which option can I run on my server?',
        'Refercent publishes the source under the GNU AGPL v3. You can run the application and its PostgreSQL database on infrastructure you manage.',
      ],
      [
        'When is a new campaign unnecessary?',
        'Use a separate channel label if one partner wants to compare a newsletter and a video under the same terms. Create a program when the terms differ.',
      ],
    ],
  ),
  firstpromoter: alternatives(
    'firstpromoter',
    'Rewardful suits a single campaign with many affiliates. Tolt includes automatic payouts. Pick Refercent if you need to inspect the commission rules in code.',
    [
      ['rewardful', 'One campaign with more than 1,000 affiliates'],
      ['tolt', 'Five programs with automatic payments'],
      ['refercent', 'Recurring sales from a self-hosted payment integration'],
      ['affonso', 'Search for publishers and accept marketplace applications'],
    ],
    'Preserve commissions on existing subscriptions',
    [
      'Before a move, separate customers who still earn a partner commission from those whose commission period has ended. Keep the first paid invoice date for each customer. Restarting a twelve-month period at migration would change the agreement.',
      'Test a renewal with no new referral click. Then refund part of an older order. Compare the partner, the remaining balance and the reason for each change.',
      'Stay with FirstPromoter if its existing Stripe history import or its Recurly and Braintree connections would take more work to replace than the change saves.',
    ],
    [
      [
        'Which service fits a campaign with 1,500 partners?',
        'Rewardful Starter allows unlimited affiliates in one campaign. Check the monthly revenue ceiling before choosing it for a large group.',
      ],
      [
        'Does moving the partner list move subscriptions?',
        'No. A partner record identifies the person who earns commission. You also need the link between that person and each paying customer.',
      ],
      [
        'What if I use Chargebee?',
        'Tolt lists Chargebee among its billing connections. Check the events for upgrades and refunds against the rules you use today.',
      ],
      [
        'Can a customer change payment providers?',
        'Plan a separate mapping for the new customer ID. In Refercent, matching text in two providers does not establish a shared identity.',
      ],
      [
        'How can I compare commission amounts?',
        'Pick an invoice with a known price and rate. Calculate the expected amount, then compare it with each ledger in the same currency.',
      ],
    ],
  ),
  tolt: alternatives(
    'tolt',
    'For bulk partner payments, consider Rewardful or FirstPromoter. Choose Refercent if your finance team already has a process for sending money.',
    [
      ['refercent', 'Export eligible balances and pay from your own account'],
      ['rewardful', 'Prepare PayPal or Wise payments for one campaign'],
      ['firstpromoter', 'Use mass payouts with several billing systems'],
      ['affonso', 'Find partners first and add managed payouts on a higher plan'],
    ],
    'Decide who will send the money',
    [
      'Start with the last completed payment run. Count the transfers and check which currencies and payment methods partners chose. Find out who would collect missing account details and resolve a rejected transfer.',
      'For self-hosted Refercent, compare the balance export with the file your bank accepts. Check the column names and currency codes. One file can list several currencies, so total each currency separately.',
      'Tolt can still be the better choice if you want automatic payments and tax forms in the same service. Compare the payout fee with the time your team would spend on those tasks.',
    ],
    [
      [
        'Which option lists mass bank transfers?',
        'FirstPromoter lists bank transfer among its mass payout methods. Check availability for the countries where your partners receive funds.',
      ],
      [
        'Can I keep outstanding commissions at the old service?',
        'Check how long you can access and pay those balances after cancellation. Keep the old service active until you have a record of each open amount.',
      ],
      [
        'What belongs in a payment reference?',
        'Use an ID you can match to a receipt from the bank or payment service. Avoid partner names and payment account details.',
      ],
      [
        'Does a CSV file prove that funds arrived?',
        'No. An export lists amounts due. Use the payment service receipt and transfer status to check delivery.',
      ],
      [
        'Which Affonso plan includes partner payments?',
        'Growth adds managed payouts. The entry plan is more suitable if recruitment is the immediate need.',
      ],
    ],
  ),
  affonso: alternatives(
    'affonso',
    'For an existing network, Refercent supports direct invitations. Rewardful fits one hosted campaign. Tolt can send payments for you.',
    [
      ['refercent', 'Publish your own directory or invite selected partners'],
      ['rewardful', 'Give a small team one campaign'],
      ['firstpromoter', 'Separate partners into three campaigns'],
      ['tolt', 'Put the portal on your domain and send payments automatically'],
    ],
    'Check how partners find the program',
    [
      'Count the applications you received through the marketplace last month. Compare them with direct invitations and referrals from existing partners. Track how many applicants in each group brought in a paying customer.',
      'A directory on your site gives publishers a place to apply. You still need a way to bring them there. If marketplace discovery accounts for most of your new partners, keeping Affonso can make more sense.',
      'For a private network, start with a small set of invitations. Ask one partner to open a link on a phone and another to check the amount after a test sale.',
    ],
    [
      [
        'Can a program stay private on Refercent?',
        'Yes. Disable the public listing and send each partner an invitation. The invitation can be used once.',
      ],
      [
        'Which option offers a branded portal on the entry plan?',
        'Tolt Growth includes a portal on your domain. Rewardful offers its branded portal on Growth, above Starter.',
      ],
      [
        'Do I need a marketplace for an agency network?',
        'If you know the agencies, direct invitations can be enough. A marketplace helps when you need to find new candidates.',
      ],
      [
        'How do I compare a yearly offer with a monthly one?',
        'Compare the amount due for a full year in the same currency. Include any extra seats, payout fees and the cost of hosting.',
      ],
      [
        'What should I put on a signup page?',
        'Explain which sales qualify, how long referrals last, when commissions become payable and how you handle refunds. Include a contact for questions.',
      ],
    ],
  ),
  dub: alternatives(
    'dub',
    'Rewardful and FirstPromoter add no fee to payouts. Tolt charges 2%. Refercent is the one you can read, change and run on your own server.',
    [
      ['refercent', 'Public source code, with no limit on sales or payouts'],
      ['rewardful', 'Bulk PayPal and Wise payments with no platform fee'],
      ['firstpromoter', 'Mass payouts for up to 1,000 affiliates'],
      ['tolt', 'Automatic payouts for a 2% fee'],
    ],
    'Add the payout fee to the subscription',
    [
      'Take a program that pays $5,000 in commissions a month. Dub needs Advanced at that volume, so you pay $300 plus a $250 fee. On Tolt, the fee is $100 on top of the plan that fits your sales.',
      'Rewardful and FirstPromoter prepare the bulk payment, and PayPal or Wise moves the money. You pay the charges of that service.',
      'Stay with Dub if you use its short links for the rest of your marketing. One account then holds your campaign links and your partner links.',
    ],
    [
      [
        'Which option has no limit on partner sales?',
        'Refercent sets none, on your server or on a hosted plan. The others move you to a higher plan as sales or payouts grow.',
      ],
      [
        'How do I bring my partners over?',
        'Export the partner list and rename the columns to name, email, code and coupon. Refercent imports up to 500 rows from one CSV file.',
      ],
      [
        'What about customers who already renew?',
        'Export the partner for each customer. Pay renewals from the old ledger until a test renewal credits the right partner in the new one.',
      ],
      [
        'Who handles tax forms?',
        'Tolt lists W-9 and W-8 forms and 1099 filing on each plan, and Dub lists tax compliance. With Refercent, you collect the forms yourself.',
      ],
      [
        'Can I test Refercent without an account?',
        'Yes. Start it with Docker Compose on your computer and record a test sale. The guide is in the repository README.',
      ],
    ],
  ),
};

export const buyerGuide: Guide = {
  title: 'Best affiliate software for Stripe and Turmite',
  description:
    'Refercent supports Stripe and Turmite on your server. For hosted affiliate software, compare the work each service handles and its monthly revenue limit.',
  columns: ['Software', 'Monthly cost', 'Partner revenue per month'],
  rows: (['refercent', ...vendors] as const).map((key) => [
    plan(key),
    key === 'affonso' ? `${offers[key].price} billed annually` : offers[key].price,
    offers[key].limit,
  ]),
  sources: ['refercent', ...vendors],
  heading: 'Test one order before you choose',
  paragraphs: [
    'Use a test order for $80 with a 25% commission. Check that the partner earns $20. Send the same payment event again. The total should stay at $20.',
    'Refund $20 of the sale. If the program reduces commissions in proportion to refunds, the partner should now have $15. Check that both the merchant and the partner can account for the $5 change.',
    'Test one more case that matters to your business. A subscription company can check the next invoice. A publisher can use two links to compare a podcast with an email campaign.',
  ],
  questions: [
    [
      'Which of these is open source?',
      'Refercent. You can run the whole application under the GNU AGPL v3. Dub publishes its links product and took the partner program out of the public repository in October 2026.',
    ],
    [
      'Which tool fits a team that runs its own servers?',
      'Refercent lets the team host the application and database together. Include upgrades and recovery tests in the operating budget.',
    ],
    [
      'Are partner revenue and partner earnings the same?',
      'No. Revenue is the value of sales that partners bring in. Earnings are the commissions that partners receive under the program rules.',
    ],
    [
      'Which tools can help with partner recruitment?',
      'Affonso includes partner search and a marketplace. Refercent lists programs on your own site for people who already know where to apply.',
    ],
    [
      'What if I sell through Turmite?',
      'Refercent can match a registered order to a signed Turmite notification. Test a completed payment and a refund before you open the program.',
    ],
    [
      'How should I compare payouts?',
      'Check who sends the payment, who pays transfer fees and what happens when a transfer fails. Ask for a sample statement in each currency you use.',
    ],
  ],
};
