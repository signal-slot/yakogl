attribute vec4 a_position;
attribute vec4 a_b;
varying mediump float b;
varying mediump float e;
varying mediump float g;
void main()
{
	gl_Position = a_position;
	b = a_b.x;
	e = a_b.y;
	g = a_b.z;
}
