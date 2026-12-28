attribute vec4 dEQP_Position;
vec4 o = vec4(4.0, 4.5, -5.0, -6.75) - vec4(3.0, 4.5, -5.5, -7.5);
bool j = float(3) + 0.001 >= float(2);
const int k = 1;
attribute float l;
attribute float m;
int n = 0;
varying mediump vec4 i;

void main()
{
	gl_Position = dEQP_Position;
	i = o.spqt;
	if (j)
		i = vec4(n, m, m, l).qspt;
	else 
		j = bool(k);
}
