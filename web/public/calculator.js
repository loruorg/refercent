(() => {
  const sale = document.querySelector('#sale');
  const rate = document.querySelector('#rate');
  function calculate() {
    const amount = Number(sale.value);
    const percent = Number(rate.value);
    const usd = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' });
    document.querySelector('output#amount').textContent = '$' + amount.toLocaleString('en-US');
    document.querySelector('output#percent').textContent = percent + '%';
    document.querySelector('output#commission').textContent = usd.format((amount * percent) / 100);
  }
  sale.addEventListener('input', calculate);
  rate.addEventListener('input', calculate);
})();
