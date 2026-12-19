attribute vec4 dEQP_Position;
uniform mediump float o;
invariant varying mediump float g;

void main()
{
	gl_Position = dEQP_Position;
	g = 1.0 < float(false) * o ? 2.0 : o;
}
