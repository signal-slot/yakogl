attribute vec4 dEQP_Position;
const float j = -5.5 + float(0.5);
attribute float i;
const int e = int(2.0) - int(3.0);
const bool f = e != -1;
const int g = (-5);
attribute float h;
varying mediump float c;

void main()
{
	gl_Position = dEQP_Position;
	c = float(j) - i;
	float d = h - float(g);
	d = d * -0.5;
	if (f)
		c = float(e);
	else 
		c = float(true) * c;
	c = float(3.0) + d;
}
