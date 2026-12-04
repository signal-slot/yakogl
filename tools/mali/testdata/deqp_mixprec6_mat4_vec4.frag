const highp mat4 in0 = mat4(1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2, -0.3, 0.2, 1.0);
varying highp vec4 v_coords;

void main (void)
{
    highp vec4 res = in0 * v_coords;
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);
}
