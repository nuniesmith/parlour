// What a library's page is searched for, narrowed to and ordered by, by the
// server's names for it. '' is nothing. The page keeps this for Back (R25-71).
export const nothingChosen = {
  q: '',
  kind: '',
  genre: '',
  rating: '',
  year: '',
  unwatched: '',
  favorite: '',
  sort: 'title',
  /** A music library's songs, which have an order of their own. */
  songSort: 'title',
  liked: '',
};

export type Chosen = typeof nothingChosen;
