attribute highp vec4 a_position;
attribute highp vec4 a_coords;
varying mediump vec4 v_color;
void main (void)
{
	bool isOk = gl_MaxCombinedTextureImageUnits == (96 + int(floor(a_coords.x * 4.0) + 0.05));
	v_color = isOk ? vec4(0.0, 1.0, 0.0, 1.0) : vec4(1.0, 0.0, 0.0, 1.0);
	gl_Position = a_position;
}
