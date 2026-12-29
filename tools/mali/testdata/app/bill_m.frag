precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
void main(){ gl_FragColor=vec4(normalize(v_n)*0.5+0.5,1.0)*v_uv.xyxy+vec4(v_p,0.0); }
