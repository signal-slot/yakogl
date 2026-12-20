attribute vec4 dEQP_Position;
const bool j = (bool(false));
attribute float i;
const bool h = ivec4(2, j, -2, -2.0) == ivec4(10.75, 4.75, -0.5, 1);
int g = ivec4(3.0, true, 2, 2).b;
varying mediump vec4 b;

void main()
{
	gl_Position = dEQP_Position;
	b = vec4(-0.25, j, i, h) * vec4(2.0, -1, true, g);
}
