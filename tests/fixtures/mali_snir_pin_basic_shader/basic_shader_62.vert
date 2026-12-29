attribute vec4 dEQP_Position;
attribute float i;
attribute float f;
float g = float(-7.75) * float(-15);
uniform mediump float h;
varying mediump float e;

void main()
{
	gl_Position = dEQP_Position;
	e = i * -0.5;
	if (false)
		g = float(-0.75) + float(h);
	e = f * float(e);
	e = e;
}
