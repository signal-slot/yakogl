attribute mediump vec2 a_coord;
void main (void)
{
	gl_Position = vec4(a_coord, 0.0, 1.0);
}
