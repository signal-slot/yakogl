varying highp vec4 v_coords;
const highp mat4 in1 = mat4(1.2, 0.1, -0.2, 0.1, -0.2, 0.8, 0.1, 0.2, 0.4, -0.1, -1.1, 0.3, 0.1, -0.2, 0.3, 0.9);

void main (void)
{
    highp vec4 res = v_coords * in1;
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);
}
