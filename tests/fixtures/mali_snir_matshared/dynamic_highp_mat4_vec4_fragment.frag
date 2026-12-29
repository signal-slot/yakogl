varying highp mat4 v_mat4;
varying highp vec4 v_coords;

void main (void)
{
    highp vec4 res = v_mat4 * v_coords;
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);
}
