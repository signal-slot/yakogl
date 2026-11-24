/* gl_nir_link_uniforms' update_array_sizes keeps a size another stage
 * reads to the end: the vertex shader reads u_arr[5], its last element,
 * the fragment shader u_arr[1]; neither stage shrinks it. */
attribute vec4 a_pos;
uniform vec4 u_arr[6];
uniform vec4 u_after;
varying vec4 v_col;
void main()
{
	v_col = a_pos;
	gl_Position = a_pos * u_after + u_arr[5];
}
