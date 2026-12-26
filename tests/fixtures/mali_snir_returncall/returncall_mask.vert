attribute vec2 a_position;
attribute vec2 a_coord;
varying vec2 v_coord;

void main (void)
{
	gl_Position = vec4(a_position, 0.0, 1.0);
	v_coord = a_coord;
}
