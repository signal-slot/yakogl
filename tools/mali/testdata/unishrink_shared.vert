/* gl_nir_link_uniforms' update_array_sizes over both stages: the vertex
 * shader reads u_arr[1], the fragment shader u_arr[4], so both stages take
 * the program's highest element: 5 of 8. */
attribute vec4 a_pos;
uniform vec4 u_arr[8];
uniform vec4 u_after;
varying vec4 v_col;
void main()
{
	v_col = a_pos;
	gl_Position = a_pos * u_after + u_arr[1];
}
