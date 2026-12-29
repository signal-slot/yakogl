precision mediump float;
uniform mediump float u_k;
varying mediump vec4 v_color;
void main (void)
{
	gl_FragColor = vec4(gl_DepthRange.far * u_k, gl_FragCoord.x * 0.25, v_color.z, 1.0);
}
