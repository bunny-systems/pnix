# Written by pnix, changes are overwritten by `pnix init`.
seconds:
let
  remainder = number: divisor: number - number / divisor * divisor;
  twoDigits = number: if number < 10 then "0${toString number}" else toString number;

  isLeapYear = year: remainder year 4 == 0 && (remainder year 100 != 0 || remainder year 400 == 0);
  daysInYear = year: if isLeapYear year then 366 else 365;
  daysInMonths = year: [
    31
    (if isLeapYear year then 29 else 28)
    31
    30
    31
    30
    31
    31
    30
    31
    30
    31
  ];

  yearAndDay =
    year: day:
    if day < daysInYear year then
      { inherit year day; }
    else
      yearAndDay (year + 1) (day - daysInYear year);

  monthAndDay =
    month: day: months:
    if day < builtins.head months then
      { inherit month day; }
    else
      monthAndDay (month + 1) (day - builtins.head months) (builtins.tail months);

  inYear = yearAndDay 1970 (seconds / 86400);
  inMonth = monthAndDay 1 inYear.day (daysInMonths inYear.year);
in
builtins.concatStringsSep "" [
  (toString inYear.year)
  (twoDigits inMonth.month)
  (twoDigits (inMonth.day + 1))
  (twoDigits (remainder (seconds / 3600) 24))
  (twoDigits (remainder (seconds / 60) 60))
  (twoDigits (remainder seconds 60))
]
