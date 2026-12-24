precision mediump float;
varying float v_in0;
uniform int ref_out0;
int g;

int func (int a, int b)
{
	return b + a;
}

void main ()
{
	int o = func(g = int(v_in0), --g);
	gl_FragColor = vec4(o == ref_out0);
}
