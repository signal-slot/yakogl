/* gl_nir_link_uniforms' update_array_sizes in the vertex shader: u_arr is
 * read at element 2 only, so the link shrinks it to 3 elements and u_after
 * moves up. The fragment shader has no uniform. */
attribute vec4 a_pos;
uniform vec4 u_arr[6];
uniform vec4 u_after;
varying vec4 v_col;
void main()
{
	v_col = a_pos;
	gl_Position = a_pos * u_after + u_arr[2];
}
