/* gl_nir_link_uniforms' update_array_sizes in the fragment shader: u_arr
 * is read at element 3 only, so the link shrinks it to 4 elements and
 * u_after moves up. The vertex shader has no uniform. */
attribute vec4 a_pos;
varying vec4 v_col;
void main()
{
	v_col = a_pos;
	gl_Position = a_pos;
}
