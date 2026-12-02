attribute vec4 dEQP_Position;
uniform mediump int e;
const float d = -1.0 * float(-1.0);
varying mediump vec4 c;

void main()
{
	gl_Position = dEQP_Position;
	c = vec4(-1.0, int(8), float(e), bool(d));
	-2.0 != float(false);
}
